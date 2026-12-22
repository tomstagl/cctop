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
}

impl<W: Write> QuietBackend<W> {
    pub fn new(writer: W) -> Self {
        QuietBackend {
            writer,
            cursor_shown: None,
            cursor_at: None,
            open: false,
        }
    }

    /// The writer (tests read the bytes from it).
    pub fn writer(&self) -> &W {
        &self.writer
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
        if !self.open {
            queue!(self.writer, BeginSynchronizedUpdate)?;
            self.open = true;
        }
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
        self.ct().hide_cursor()
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        if self.cursor_shown == Some(true) {
            return Ok(());
        }
        self.cursor_shown = Some(true);
        self.cursor_at = None;
        self.ct().show_cursor()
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
        self.ct().set_cursor_position(p)
    }

    fn clear(&mut self) -> io::Result<()> {
        self.cursor_at = None;
        self.ct().clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> io::Result<()> {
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

    #[test]
    fn the_first_frame_writes_its_cells() {
        let mut t = term();
        t.clear().unwrap();
        let cleared = len(&t);
        draw(&mut t, "hello", None);
        let new = &t.backend().writer()[cleared..];
        assert!(new.starts_with(BEGIN), "{new:?}");
        assert!(new.ends_with(END), "{new:?}");
        assert_eq!(count(new, b"hello"), 1, "{new:?}");
        assert!(!t.backend().writer()[..cleared]
            .windows(BEGIN.len())
            .any(|w| w == BEGIN));
    }
}
