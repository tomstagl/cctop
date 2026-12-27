import type { Register, RenderChildren } from 'claude-code';

// What a mod can do on Claude Desktop and in VS Code (issue #81). Not part of
// cctop's plugin. `/host-probe` opens a pane whose buttons run one check each;
// docs/verification/pane.md has the steps.

const PANE = 'host-probe';
const REDRAW_MS = 2000;

type Draw = 'none' | 'still' | 'once' | 'loop' | 'tick';
let shown: Draw = 'none';
let draws = 0;
let spun = 0;
let redraws: { cancel: () => void } | null = null;
const said: string[] = [];

/** Bars, whose heights change with `n`. `move`: how they get there. */
function bars(n: number, move: '' | 'once' | 'loop'): string {
  const rects = Array.from({ length: 24 }, (_, i) => {
    const h = 10 + ((i * 7 + n * 13) % 80);
    return `<rect class="b" x="${i * 13}" y="${100 - h}" width="10" height="${h}" fill="#3b82f6"/>`;
  }).join('');
  const how = move === 'loop' ? '1s ease-in-out infinite alternate' : '0.5s ease-out 1';
  const css = move === '' ? '' : `<style>@keyframes g{from{transform:scaleY(.2)}to{transform:scaleY(1)}}.b{transform-origin:0 100px;animation:g ${how}}@media (prefers-reduced-motion: reduce){.b{animation:none}}</style>`;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="312" height="110" viewBox="0 0 312 110">${css}${rects}<text x="0" y="109" font-family="system-ui" font-size="9" fill="#888">drawing ${n}</text></svg>`;
}

const reason = (e: unknown): string => (e instanceof Error ? `${e.name}: ${e.message}` : String(e));

export const register: Register = (on) => {
  on('session.start', async ($, e, next) => {
    await $.command.register({ name: 'host-probe', description: 'Check what a mod can do in this app (cctop issue 81)' });
    return next(e);
  });

  on('command.run', { command: 'host-probe' }, async ($) => {
    const { isPlaced } = await $.ui.open({ id: PANE, title: 'host probe' });
    return { text: `host probe: ${isPlaced ? 'the pane is on screen' : 'the pane has no place yet'}` };
  });

  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    draws += 1;
    const { Box, Text, Button } = $.ui.resolve(e);
    const redraw = (): void => $.ui.invalidate('ui.render');
    const say = (text: string): void => {
      said.push(text);
      $.ui.log(`host-probe: ${text}`, { to: 'debug' });
      redraw();
    };
    const show = (what: Draw): void => {
      redraws?.cancel();
      redraws = null;
      shown = what;
      spun += 1;
      if (what === 'still') {
        redraws = $.clock.every(REDRAW_MS, () => {
          spun += 1;
          $.ui.invalidate('ui.render');
        });
      }
      redraw();
    };
    const run = async (): Promise<void> => {
      try {
        const { exitCode, stdout } = await $.process.run(['/bin/echo', 'hello']);
        say(`1a process.run: exit ${exitCode}, "${stdout.trim()}"`);
      } catch (err) {
        say(`1a process.run failed: ${reason(err)}`);
      }
    };
    const open = async (): Promise<void> => {
      try {
        const { token } = await $.process.open({ argv: ['/bin/cat'] });
        await $.process.send({ token, text: 'hello\n' });
        const piece = await $.process.read({ token });
        await $.process.close({ token });
        say(`1b process.open: ${JSON.stringify(piece)}`);
      } catch (err) {
        say(`1b process.open failed: ${reason(err)}`);
      }
    };
    const picture = (): RenderChildren => {
      if (shown === 'none' || shown === 'tick') return null;
      if (e.surface === 'terminal') return <Text>This surface draws no Svg.</Text>;
      const { Svg } = $.ui.resolve(e);
      return <Svg source={bars(spun, shown === 'still' ? '' : shown)} alt={`bars, drawing ${spun}`} width={312} height={110} />;
    };
    const client = (): RenderChildren => {
      if (shown !== 'tick') return null;
      if (e.surface !== 'terminal' && e.surface !== 'desktop') return <Text>This surface has no Client.</Text>;
      const { Client } = $.ui.resolve(e);
      return <Client key="tick" module="./tick.tsx" width="100%" height={1} />;
    };
    return (
      <Box flexDirection="column" gap={1}>
        <Text>{`surface ${e.surface} · ${e.props.placement ?? 'no placement'} · room ${JSON.stringify(e.viewport ?? null)} · drawn ${draws} times`}</Text>
        <Box flexWrap="wrap" gap={1}>
          <Button key="run" label="1a run" onPress={run} />
          <Button key="open" label="1b open" onPress={open} />
          <Button key="still" label="2 redraw every 2 s" onPress={() => show('still')} />
          <Button key="once" label="3a move once" onPress={() => show('once')} />
          <Button key="loop" label="3b loop" onPress={() => show('loop')} />
          <Button key="tick" label="4 tick" onPress={() => show('tick')} />
          <Button key="none" label="stop" onPress={() => show('none')} />
        </Box>
        {picture()}
        {client()}
        {said.slice(-6).map((line, i) => (
          <Text key={`said${i}`}>{line}</Text>
        ))}
      </Box>
    );
  });
};
