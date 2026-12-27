import type { ClientModule } from 'claude-code';

// Check 4: a region that ticks by itself, and what it is told of the window.
const Tick: ClientModule<null, number> = (_, surface) => {
  const { Text } = surface.elements;
  if (surface.state === undefined) {
    let ticks = 0;
    surface.setState(0);
    surface.every(1000, () => surface.setState((ticks += 1)));
  }
  const focus = surface.isWindowFocused ? 'has the focus' : 'has no focus';
  const motion = surface.isMotionReduced ? 'reduced motion' : 'motion allowed';
  return <Text>{`tick ${surface.state ?? 0} · window ${focus} · ${motion} · ${surface.columns} x ${surface.rows}`}</Text>;
};

export default Tick;
