//! A terminal backend that writes nothing when nothing changed (#75).
//!
//! ratatui 0.29 calls the backend on every `draw`, even when no cell
//! differs: `CrosstermBackend::draw` then still ends with its colour and
//! attribute resets, and the terminal hides the cursor again. An idle
//! dashboard drawn four times a second sent about 100 bytes a second that
//! way, enough to keep a terminal such as iTerm2 from ever resting.
//! `QuietBackend` drops all of that: an empty diff writes no byte, the
//! cursor codes go out only when the cursor's state changes, and a real
//! update is wrapped in a synchronized update (DEC mode 2026) so the
//! terminal shows it whole. Nothing here queries the terminal.

use std::io::{self, Write};

use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::queue;
use crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use ratatui::backend::{Backend, ClearType, CrosstermBackend, WindowSize};
use ratatui::buffer::Cell;
use ratatui::layout::{Position, Size};

pub struct QuietBackend<W: Write> {
    writer: W,
    /// None until the first hide or show: the terminal's state is unknown.
    cursor_shown: Option<bool>,
    /// Where the cursor was last put; None once a draw or a clear moved it.
    cursor_at: Option<Position>,
    /// A synchronized update was opened by `draw` and is closed by `flush`.
    open: bool,
    /// Synchronized updates closed: frames that changed a cell.
    updates: u64,
}

impl<W: Write> QuietBackend<W> {
    pub fn new(writer: W) -> Self {
        QuietBackend {
            writer,
            cursor_shown: None,
            cursor_at: None,
            open: false,
            updates: 0,
        }
    }

    /// How many frames changed a cell: the loop tells a frame that changed
    /// the screen from one that wrote nothing.
    pub fn updates(&self) -> u64 {
        self.updates
    }

    /// The writer (tests read the bytes from it).
    pub fn writer(&self) -> &W {
        &self.writer
    }

    /// Inside a frame the cursor codes wait for the frame's own flush, so
    /// a frame leaves in one write; alone they go out at once.
    fn flush_outside_a_frame(&mut self) -> io::Result<()> {
        if self.open {
            return Ok(());
        }
        self.writer.flush()
    }

    /// Open the frame's synchronized update, once; `flush` closes it.
    fn open_update(&mut self) -> io::Result<()> {
        if !self.open {
            queue!(self.writer, BeginSynchronizedUpdate)?;
            self.open = true;
        }
        Ok(())
    }

    /// ratatui's crossterm backend over the same writer: it turns cells
    /// and commands into bytes exactly as before.
    fn ct(&mut self) -> CrosstermBackend<&mut W> {
        CrosstermBackend::new(&mut self.writer)
    }
}

impl<W: Write> Backend for QuietBackend<W> {
    fn draw<'a, I>(&mut self, content: I) -> io::Result<()>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        let mut content = content.peekable();
        if content.peek().is_none() {
            return Ok(());
        }
        self.open_update()?;
        // Printing cells moves the terminal's cursor.
        self.cursor_at = None;
        self.ct().draw(content)
    }

    fn append_lines(&mut self, n: u16) -> io::Result<()> {
        self.cursor_at = None;
        self.ct().append_lines(n)
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        if self.cursor_shown == Some(false) {
            return Ok(());
        }
        self.cursor_shown = Some(false);
        queue!(self.writer, Hide)?;
        self.flush_outside_a_frame()
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        if self.cursor_shown == Some(true) {
            return Ok(());
        }
        self.cursor_shown = Some(true);
        self.cursor_at = None;
        queue!(self.writer, Show)?;
        self.flush_outside_a_frame()
    }

    fn get_cursor_position(&mut self) -> io::Result<Position> {
        self.ct().get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> io::Result<()> {
        let p = position.into();
        if self.cursor_at == Some(p) {
            return Ok(());
        }
        self.cursor_at = Some(p);
        queue!(self.writer, MoveTo(p.x, p.y))?;
        self.flush_outside_a_frame()
    }

    fn clear(&mut self) -> io::Result<()> {
        // A clear opens the update the next frame's flush closes (ratatui
        // clears on a resize, then draws): never a blank screen between.
        self.open_update()?;
        self.cursor_at = None;
        self.ct().clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> io::Result<()> {
        // A clear opens the update the next frame's flush closes (ratatui
        // clears on a resize, then draws): never a blank screen between.
        self.open_update()?;
        self.cursor_at = None;
        self.ct().clear_region(clear_type)
    }

    fn size(&self) -> io::Result<Size> {
        let (width, height) = crossterm::terminal::size()?;
        Ok(Size { width, height })
    }

    fn window_size(&mut self) -> io::Result<WindowSize> {
        self.ct().window_size()
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.open {
            queue!(self.writer, EndSynchronizedUpdate)?;
            self.open = false;
            // Counted as it closes: a clear before the loop's first frame
            // opens the update that frame closes.
            self.updates += 1;
        }
        self.writer.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;
    use ratatui::widgets::Paragraph;
    use ratatui::{Terminal, TerminalOptions, Viewport};

    const BEGIN: &[u8] = b"\x1b[?2026h";
    const END: &[u8] = b"\x1b[?2026l";
    const HIDE: &[u8] = b"\x1b[?25l";

    fn term() -> Terminal<QuietBackend<Vec<u8>>> {
        Terminal::with_options(
            QuietBackend::new(Vec::new()),
            TerminalOptions {
                viewport: Viewport::Fixed(Rect::new(0, 0, 20, 3)),
            },
        )
        .unwrap()
    }

    fn draw(t: &mut Terminal<QuietBackend<Vec<u8>>>, text: &str, cursor: Option<(u16, u16)>) {
        t.draw(|f| {
            f.render_widget(Paragraph::new(text.to_string()), f.area());
            if let Some(c) = cursor {
                f.set_cursor_position(c);
            }
        })
        .unwrap();
    }

    fn len(t: &Terminal<QuietBackend<Vec<u8>>>) -> usize {
        t.backend().writer().len()
    }

    fn count(hay: &[u8], needle: &[u8]) -> usize {
        hay.windows(needle.len()).filter(|w| *w == needle).count()
    }

    #[test]
    fn an_unchanged_frame_writes_nothing() {
        let mut t = term();
        draw(&mut t, "hello", None);
        let first = len(&t);
        assert!(first > 0);
        draw(&mut t, "hello", None);
        assert_eq!(len(&t), first, "{:?}", &t.backend().writer()[first..]);
    }

    #[test]
    fn a_changed_frame_is_one_synchronized_update() {
        let mut t = term();
        draw(&mut t, "hello", None);
        let first = len(&t);
        draw(&mut t, "hallo", None);
        let new = &t.backend().writer()[first..];
        assert!(new.starts_with(BEGIN), "{new:?}");
        assert!(new.ends_with(END), "{new:?}");
        assert!(new.contains(&b'a'), "{new:?}");
        assert_eq!(count(new, BEGIN), 1);
        assert_eq!(count(new, END), 1);
    }

    #[test]
    fn only_a_changed_frame_counts_as_an_update() {
        let mut t = term();
        assert_eq!(t.backend().updates(), 0);
        draw(&mut t, "hello", None);
        assert_eq!(t.backend().updates(), 1);
        draw(&mut t, "hello", None);
        assert_eq!(t.backend().updates(), 1);
        draw(&mut t, "hallo", None);
        assert_eq!(t.backend().updates(), 2);
    }

    #[test]
    fn the_cursor_is_hidden_once() {
        let mut t = term();
        for text in ["one", "two", "three"] {
            draw(&mut t, text, None);
        }
        assert_eq!(count(t.backend().writer(), HIDE), 1);
    }

    #[test]
    fn a_cursor_left_in_place_writes_nothing() {
        let mut t = term();
        draw(&mut t, "hello", Some((2, 1)));
        let first = len(&t);
        draw(&mut t, "hello", Some((2, 1)));
        assert_eq!(len(&t), first);
        draw(&mut t, "hello", Some((3, 1)));
        let new = &t.backend().writer()[first..];
        assert!(count(new, b"\x1b[2;4H") == 1, "{new:?}");
    }

    /// Counts the flushes that sent bytes.
    #[derive(Default)]
    struct Flushes(Vec<u8>, usize, usize);
    impl Write for Flushes {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.extend_from_slice(buf);
            self.1 += buf.len();
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            if self.1 > 0 {
                self.2 += 1;
                self.1 = 0;
            }
            Ok(())
        }
    }

    #[test]
    fn a_frame_leaves_in_one_flush() {
        let mut t = Terminal::with_options(
            QuietBackend::new(Flushes::default()),
            TerminalOptions {
                viewport: Viewport::Fixed(Rect::new(0, 0, 20, 3)),
            },
        )
        .unwrap();
        // The first frame hides the cursor, the second shows and moves it.
        t.draw(|f| f.render_widget(Paragraph::new("one"), f.area()))
            .unwrap();
        t.draw(|f| {
            f.render_widget(Paragraph::new("two"), f.area());
            f.set_cursor_position((1, 1));
        })
        .unwrap();
        assert_eq!(t.backend().writer().2, 2);
        // Alone, a cursor code still goes out at once.
        t.hide_cursor().unwrap();
        assert_eq!(t.backend().writer().2, 3);
    }

    #[test]
    fn the_first_frame_writes_its_cells() {
        let mut t = term();
        t.clear().unwrap();
        let updates = t.backend().updates();
        draw(&mut t, "hello", None);
        assert_eq!(
            t.backend().updates(),
            updates + 1,
            "the frame after a clear counts"
        );
        let all = t.backend().writer();
        assert_eq!(count(all, b"hello"), 1, "{all:?}");
    }

    /// Review of #75, 3: a clear (ratatui's on a resize, ours at the
    /// start) and the frame drawn after it are one synchronized update,
    /// so the terminal never shows the blank screen between them.
    #[test]
    fn a_clear_and_the_frame_after_it_are_one_update() {
        let mut t = term();
        draw(&mut t, "hello", None);
        let before = len(&t);
        t.clear().unwrap();
        draw(&mut t, "world", None);
        let new = &t.backend().writer()[before..];
        let at = |needle: &[u8]| new.windows(needle.len()).position(|w| w == needle);
        // ratatui may move the cursor first; the clear itself is inside.
        assert!(at(BEGIN) < at(b"\x1b[J"), "{new:?}");
        assert!(new.ends_with(END), "{new:?}");
        assert_eq!(count(new, BEGIN), 1, "{new:?}");
        assert_eq!(count(new, b"world"), 1, "{new:?}");
    }
}
