// The pane minimised on Claude Desktop (#83): one gauge and one number, read at
// a glance and without a press. From the engine's own figures, so it is there
// also where `cctop` cannot run.
import type { ElementTable, RenderElement } from 'claude-code';
import type { Model } from '../model';

export type WidgetElements = Pick<ElementTable<'terminal'>, 'Box' | 'Text' | 'Progress'>;

export function renderWidget(model: Model, el: WidgetElements): RenderElement {
  const { Box, Text, Progress } = el;
  const context = model.usage?.context;
  const share = context?.tokens === undefined || context.window <= 0 ? null : context.tokens / context.window;
  if (share === null) return <Text dimColor>Context: no answer yet</Text>;
  const percent = `${Math.round(share * 100)} %`;
  return (
    <Box flexDirection="column">
      <Text size="title" weight="bold">
        {percent}
      </Text>
      <Progress label="Context" value={Math.min(1, share)} valueText={percent} />
    </Box>
  );
}
