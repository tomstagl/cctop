// Headless stand-ins for what Claude Code hands a hooks module: a fake `$`
// (`fakeEngine`) whose every side effect lands in an inspectable field, and a
// fake `on` (`fakeOn`) that records registrations and dispatches an event
// through them with a working `next`. Nothing here talks to Claude Code.
//
// Why not the engine's own kit (`claude plugin test`, 'claude-code/testing',
// in the d.ts since 2.1.272): it runs a plugin "in an environment like the one
// its hooks run in (no fs, network or process)", and the pane is built on
// `$.process.run` (`cctop query`) and `$.fs.write` (the marker), so nothing
// past session.start would run under it. This fake keeps those nouns; what it
// implements is checked against the contract by `satisfies` (below), so a
// regenerated d.ts fails the typecheck here too.
//
// Importing this module also installs the two JSX globals a hooks module
// compiles against (`h`, `Fragment`): the engine provides them in its own
// environment, Node does not, so they must exist before a render hook runs.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type {
  AgentInfo,
  CommandSpec,
  ConfigRow,
  Elements,
  NotifyOptions,
  ElementTable,
  EngineInterface,
  FsReadCall,
  FsReadOptions,
  HookFailure,
  On,
  PaneCloseArgs,
  PaneOpenArgs,
  ProcessRunResult,
  PromptBox,
  PromptFillArgs,
  PromptFilled,
  RenderElement,
  RenderInput,
  RenderSurface,
  RenderNode,
  ResolveInput,
  SessionInfo,
  SessionUsage,
  SiteView,
  StoreDeleteCall,
  StoreGetCall,
  StoreSetCall,
  Timer,
  UiBlitArgs,
  UiBlitResult,
  UiCopyArgs,
  UiCopyResult,
  UiNotifyResult,
  UiPane,
  UiViewResult,
} from 'claude-code';

type Props = Record<string, unknown>;

// JSX children as `h` receives them, flattened to what an element holds:
// nested lists flattened, numbers drawn as their string, `false`/`null`/
// `undefined` (and `true`, as React) dropped.
function normalizeChildren(children: unknown[]): RenderNode[] {
  const out: RenderNode[] = [];
  const visit = (c: unknown): void => {
    if (c === null || c === undefined || typeof c === 'boolean') return;
    if (Array.isArray(c)) {
      c.forEach(visit);
      return;
    }
    out.push(typeof c === 'number' ? String(c) : (c as RenderNode));
  };
  children.forEach(visit);
  return out;
}

// The JSX factory: a function tag is called with its props (children among
// them, as the engine's `h` does); a string tag becomes a plain element.
function h(tag: unknown, props: Props | null | undefined, ...children: unknown[]): unknown {
  const kids = normalizeChildren(children);
  const all: Props = { ...(props ?? {}) };
  if (kids.length > 0) all.children = kids;
  if (typeof tag === 'function') return (tag as (p: Props) => unknown)(all);
  return { type: tag, props: props ?? {}, children: kids };
}

// `<>...</>`: a column Box around the children.
function Fragment(props: { children?: RenderNode[] }): RenderElement {
  return { type: 'Box', props: { flexDirection: 'column' }, children: props.children ?? [] };
}

// The shipped charts.wasm, compiled once per test process.
let compiled: Promise<WebAssembly.Module> | null = null;
function chartsModule(): Promise<WebAssembly.Module> {
  compiled ??= (async () => {
    const bytes = readFileSync(join(__dirname, '..', '..', '..', 'plugin', 'hooks', 'charts.wasm'));
    const wa = (globalThis as unknown as { WebAssembly: { compile(b: Uint8Array): Promise<WebAssembly.Module> } }).WebAssembly;
    return wa.compile(bytes);
  })();
  return compiled;
}

const globals = globalThis as unknown as Record<string, unknown>;
globals.h = h;
globals.Fragment = Fragment;

// The text of a Text-like subtree: strings and nested inline elements joined.
export function textOf(node: RenderNode | RenderNode[] | undefined): string {
  if (node === undefined) return '';
  if (typeof node === 'string') return node;
  if (Array.isArray(node)) return node.map(textOf).join('');
  if ('children' in node && Array.isArray(node.children)) return textOf(node.children);
  return '';
}

// The element table `$.ui.resolve(e)` answers: tagged factories usable through
// `h`. Buttons keep their `onPress` in `presses` (by key) so a test can press.
// `surface` names whose: an app's have `Svg` and no `Raster` (#82).
export function fakeElements(presses: Map<string, () => void>, surface: RenderSurface = 'terminal'): ElementTable<'terminal'> {
  let handle = 0;
  const plain = (type: string) => (props: Props): RenderElement => {
    const { children, ...rest } = props;
    return { type, props: rest, children: (children as RenderNode[] | undefined) ?? [] } as unknown as RenderElement;
  };
  const leaf = (type: string) => (props: Props): RenderElement => {
    const { children: _children, onInput: _i, onSubmit: _s, onSelect: _o, ...rest } = props;
    return { type, props: rest, press: { plugin: 'cctop', handle: ++handle } } as unknown as RenderElement;
  };
  const Button = (props: Props): RenderElement => {
    const label = typeof props.label === 'string' ? props.label : textOf(props.children as RenderNode[] | undefined);
    const key = typeof props.key === 'string' ? props.key : label;
    if (typeof props.onPress === 'function') presses.set(key, props.onPress as () => void);
    const p: Props = { key, label };
    if (props.hotkey !== undefined) p.hotkey = props.hotkey;
    if (props.plain) p.plain = true;
    // Drawn in the label's place. Claude Code refuses the tree for any other element in it.
    const children = ((props.children as RenderNode[] | undefined) ?? []).filter((c) => c !== null && c !== undefined);
    const onlyText = (n: RenderNode): boolean => typeof n === 'string' || (n.type === 'Text' && ((n as { children?: RenderNode[] }).children ?? []).every(onlyText));
    if (!children.every(onlyText)) throw new Error(`fakeEngine: the Button ${key} holds more than text`);
    return { type: 'Button', props: p, ...(children.length === 0 ? {} : { children }), press: { plugin: 'cctop', handle: ++handle } } as unknown as RenderElement;
  };
  const Code = (props: Props): RenderElement => {
    const { children: _children, ...rest } = props;
    return { type: 'Code', props: rest } as unknown as RenderElement;
  };
  // The picture leaves keep every prop (key, size, cells, source, alt): what a test inspects.
  const picture = (type: string) => (props: Props): RenderElement => {
    const { children: _children, ...rest } = props;
    return { type, props: rest } as unknown as RenderElement;
  };
  return {
    Box: plain('Box'),
    Text: plain('Text'),
    ...(surface === 'terminal' ? { Raster: picture('Raster') } : { Svg: picture('Svg') }),
    Image: picture('Image'),
    Button,
    Input: leaf('Input'),
    Select: leaf('Select'),
    Link: plain('Link'),
    Code,
    Client: leaf('Client'),
    Progress: picture('Progress'),
  } as unknown as ElementTable<'terminal'>;
}

// One `process.run` answer: a result to resolve with, an Error to reject
// with, or a function for anything else (a never-settling promise, a counter).
export type ProcessScript = ProcessRunResult | Error | (() => Promise<ProcessRunResult>);

export type ScriptedSession = {
  id: string;
  model: string;
  turns: number;
  cwd: string;
  usage: SessionUsage;
  /** What `$.session.info()` answers; an empty `transcriptPath` is a session that keeps none. */
  info: SessionInfo;
};

/** What `$.agent.limits()` answers, unless a test replaces `agent.limits`. */
export type ScriptedAgentLimits = { concurrent: number; depth: number; isBackgroundEnabled: boolean };

export type FakeEngineOptions = {
  /** Clock start in ms since the epoch; default 2026-09-12T12:00:00Z. */
  now?: number;
  env?: Record<string, string>;
  session?: Partial<ScriptedSession>;
  /** `process.run` answers keyed by `argv.join(' ')`; anything else rejects. */
  process?: Record<string, ProcessScript>;
  store?: Record<string, unknown>;
  files?: Record<string, string>;
  plugin?: { name?: string; root?: string };
  /** `$.wasm.compile('./charts.wasm')`: the real module (default) or a rejection (`CompileError`). */
  wasm?: 'real' | 'fail';
  /**
   * `$.process.open` and its calls (Claude Code 2.1.337 and later): each open
   * is accepted (a `FakeChild` the test drives) or rejected with the Error.
   * Absent, `$.process` has no `open`, as on 2.1.332.
   */
  children?: (argv: string[]) => 'accept' | Error;
};

/** One child held open by `$.process.open`: the test writes its output and reads what was sent. */
export type FakeChild = {
  argv: string[];
  /** Every text sent to its stdin, in order. */
  sent: string[];
  closed: boolean;
  out(text: string): void;
  err(text: string): void;
  exit(code: number | null, signal?: string | null): void;
};

type ChildPieceLike = { stream: 'stdout' | 'stderr'; text: string } | { exit: { code: number | null; signal: string | null } };

type HeldChild = FakeChild & { pieces: ChildPieceLike[]; readers: { resolve(p: ChildPieceLike): void; reject(e: Error): void }[] };

function heldChild(argv: string[]): HeldChild {
  const child: HeldChild = {
    argv,
    sent: [],
    closed: false,
    pieces: [],
    readers: [],
    out: (text) => give({ stream: 'stdout', text }),
    err: (text) => give({ stream: 'stderr', text }),
    exit: (code, signal = null) => give({ exit: { code, signal } }),
  };
  const give = (piece: ChildPieceLike): void => {
    const reader = child.readers.shift();
    if (reader !== undefined) reader.resolve(piece);
    else child.pieces.push(piece);
  };
  return child;
}

/** Ends every open child, as Claude Code does at a reload ("a reload … ends it"). */
export function hostReload($: FakeEngine): void {
  for (const child of $.children?.opened ?? []) endChild(child as HeldChild);
}

function endChild(child: HeldChild): void {
  if (child.closed) return;
  child.closed = true;
  for (const reader of child.readers.splice(0)) reader.reject(new Error('fakeEngine: the child is closed'));
}

// What the fake adds on top of `EngineInterface`: the inspection points.
export type FakeExtras = {
  prompt: {
    /** Every `$.prompt.fill` text, in order. */
    fills: string[];
    /** Every `$.prompt.fill` mode, in order (`replace` when left out, as the engine takes it). */
    fillModes: string[];
    /** When set, what the person types right after the next `$.prompt.read()` answers: the draft becomes it (once). */
    typedAfterRead: string | null;
    /** What the next fills answer (`isFilled`). */
    filled: boolean;
    /** The prompt box's draft: what `$.prompt.read()` answers; a fill that took writes it per its mode. */
    draft: string;
    /** When true, `$.prompt.read()` rejects. */
    readFails: boolean;
  };
  ui: {
    /** `$.ui.invalidate` calls, counted per event name. */
    invalidates: Record<string, number>;
    logs: string[];
    toasts: string[];
    /** Every `$.ui.notify` call, in order; the next calls answer `notifyAnswer`. */
    notifies: { text: string; options: NotifyOptions | undefined }[];
    notifyAnswer: { current: UiNotifyResult };
    /** Every `$.ui.cancelNotify` key, in order. */
    cancels: string[];
    statuses: (string | undefined)[];
    opens: PaneOpenArgs[];
    closes: PaneCloseArgs[];
    /** Pane ids open right now. */
    openIds: Set<string>;
    /** What `$.ui.panes()` answers when set; otherwise each open id, shown as `shown()` says and placed. */
    panesAnswer: UiPane[] | null;
    /** Whether the surface shows the open panes: `fakeOn` with a surface answers `!surface.hidden` (the /diff panel takes the dock as a tab in front). */
    shown: () => boolean;
    /** `onPress` of every Button drawn, by key; `press(key)` runs one. */
    presses: Map<string, () => void>;
    press: (key: string) => void;
    /** Every `$.ui.place` id, in order. */
    places: string[];
    /** Every `$.ui.view` argument, in order; the next calls answer `viewAnswer`. */
    views: SiteView[];
    viewAnswer: UiViewResult;
    /** Run on every `$.ui.invalidate("ui.render")`: how `fakeOn`'s surface learns to draw. */
    renderListeners: (() => void)[];
    /** Every `$.ui.blit` argument, in order; the next calls answer `blitAnswer`. */
    blits: UiBlitArgs[];
    blitAnswer: UiBlitResult;
    /** Every `$.ui.copy` text, in order; the next calls answer `copyAnswer`. */
    copies: string[];
    copyAnswer: { current: UiCopyResult };
  };
  /** Every path `$.wasm.compile` was asked for, in order. */
  wasm: { compiles: string[] };
  clock: {
    /** Advances the clock by `ms`, firing every due timer in due order. */
    tick: (ms: number) => void;
    /** Timers armed and not cancelled. */
    pending: () => number;
  };
  store: { map: Map<string, unknown> };
  fs: { files: Map<string, string> };
  process: { calls: string[][]; script: Record<string, ProcessScript> };
  session: { scripted: ScriptedSession };
  /** `live` is what `$.agent.list()` answers. */
  agent: { scripted: ScriptedAgentLimits; live: AgentInfo[] };
  command: { registered: CommandSpec[] };
  env: { values: Record<string, string> };
  /** `$.state.get`: what it answers by `plugin/key` (unset is `undefined` at version 0), whether it rejects, every `plugin/key` read, and a gate every read waits on while set. */
  state: { values: Map<string, unknown>; fail: boolean; gets: string[]; hold: Promise<void> | null };
  /** `$.config.list()`: the `theme` row holds `theme` (no such row when undefined); rejects while `fail`; `lists` counts the reads. */
  config: { theme: string | undefined; fail: boolean; lists: number };
  /** `$.settings.read({ key })`: what it answers by key, whether it rejects, and every key read. */
  settings: { values: Record<string, unknown>; fail: boolean; reads: string[] };
  /** The children `$.process.open` started, in order; undefined without `children` in the options. */
  children: { opened: FakeChild[] } | undefined;
};

export type FakeEngine = EngineInterface & FakeExtras;

// What the fake implements, checked noun by noun against the contract: a
// `Partial` of each noun, so the nouns and methods the pane never calls stay
// out, while every method it does implement must have the contract's type.
// A regenerated d.ts that changes one (2.1.271's `clock.now`, issue #3) then
// fails `npm run typecheck` here as well as in the module (issue #4).
type Implemented = { [N in keyof EngineInterface]?: Partial<EngineInterface[N]> };

type FakeTimer = { due: number; ms: number; fn: () => void; repeat: boolean; cancelled: boolean };

// `$.process.open`, `send`, `read` and `close` over held children; the token is the child itself.
function childCalls(decide: (argv: string[]) => 'accept' | Error, opened: HeldChild[]): Pick<EngineInterface['process'], 'open' | 'send' | 'read' | 'close'> {
  const held = (token: unknown): HeldChild => {
    const child = opened.find((c) => c === token);
    if (child === undefined) throw new Error('fakeEngine: no such child');
    return child;
  };
  return {
    open: async ({ argv }: { argv: readonly string[] }) => {
      const answer = decide([...argv]);
      if (answer instanceof Error) throw answer;
      const child = heldChild([...argv]);
      opened.push(child);
      return { token: child };
    },
    send: async ({ token, text }: { token: unknown; text: string }) => {
      const child = held(token);
      if (child.closed) throw new Error('fakeEngine: the child is closed');
      child.sent.push(text);
    },
    read: ({ token }: { token: unknown }) =>
      new Promise((resolve, reject) => {
        const child = held(token);
        const piece = child.pieces.shift();
        if (piece !== undefined) resolve(piece);
        else if (child.closed) reject(new Error('fakeEngine: the child is closed'));
        else child.readers.push({ resolve, reject });
      }),
    close: async ({ token }: { token: unknown }) => endChild(held(token)),
  } as unknown as Pick<EngineInterface['process'], 'open' | 'send' | 'read' | 'close'>;
}

export function fakeEngine(opts: FakeEngineOptions = {}): FakeEngine {
  let now = opts.now ?? Date.UTC(2026, 8, 12, 12, 0, 0);
  const timers: FakeTimer[] = [];
  const arm = (ms: number, fn: () => void, repeat: boolean): Timer => {
    if (!(ms >= 1)) throw new Error(`fakeEngine: timer of ${ms} ms`);
    const t: FakeTimer = { due: now + ms, ms, fn, repeat, cancelled: false };
    timers.push(t);
    return {
      cancel: () => {
        t.cancelled = true;
      },
    };
  };
  const tick = (ms: number): void => {
    const target = now + ms;
    for (;;) {
      let due: FakeTimer | undefined;
      for (const t of timers) {
        if (!t.cancelled && t.due <= target && (due === undefined || t.due < due.due)) due = t;
      }
      if (due === undefined) break;
      now = due.due;
      if (due.repeat) due.due += due.ms;
      else due.cancelled = true;
      due.fn();
    }
    now = target;
    for (let i = timers.length - 1; i >= 0; i--) if (timers[i].cancelled) timers.splice(i, 1);
  };

  const presses = new Map<string, () => void>();
  const stateValues = new Map<string, unknown>();
  const stateGets: string[] = [];
  const elements = fakeElements(presses);
  const invalidates: Record<string, number> = {};
  const openIds = new Set<string>();
  const storeMap = new Map<string, unknown>(
    Object.entries(opts.store ?? {}).map(([k, v]) => [k, JSON.parse(JSON.stringify(v))]),
  );
  const files = new Map<string, string>(Object.entries(opts.files ?? {}));
  const script = { ...(opts.process ?? {}) };
  const calls: string[][] = [];
  const scripted: ScriptedSession = {
    id: 'fake-session',
    model: 'claude-sonnet-5',
    turns: 0,
    cwd: '/home/user/project',
    usage: { startedAt: 0, context: { window: 200000 }, rateLimits: [] },
    info: { transcriptPath: '' },
    ...opts.session,
  };
  const agentLimits: ScriptedAgentLimits = { concurrent: 20, depth: 3, isBackgroundEnabled: true };
  const env = { ...(opts.env ?? {}) };
  const registered: CommandSpec[] = [];
  const logs: string[] = [];
  const toasts: string[] = [];
  const notifies: { text: string; options: NotifyOptions | undefined }[] = [];
  const notifyAnswer: { current: UiNotifyResult } = { current: { isSent: true, channel: 'iterm2' } };
  const cancels: string[] = [];
  const statuses: (string | undefined)[] = [];
  const opens: PaneOpenArgs[] = [];
  const closes: PaneCloseArgs[] = [];
  const renderListeners: (() => void)[] = [];
  const fills: string[] = [];
  const views: SiteView[] = [];
  const viewAnswer: UiViewResult = {};
  const blits: UiBlitArgs[] = [];
  const blitAnswer: UiBlitResult = {};
  const copies: string[] = [];
  const copyAnswer: { current: UiCopyResult } = { current: { isCopied: true } };
  const compiles: string[] = [];
  const live: AgentInfo[] = [];
  const places: string[] = [];
  const opened: HeldChild[] = [];

  const engine = {
    plugin: { name: opts.plugin?.name ?? 'cctop', root: opts.plugin?.root ?? '/plugins/cctop' },
    ui: {
      invalidates,
      logs,
      toasts,
      notifies,
      notifyAnswer,
      cancels,
      notify: async (text: string, options?: NotifyOptions): Promise<UiNotifyResult> => {
        notifies.push({ text, options });
        return notifyAnswer.current;
      },
      cancelNotify: async (key: string) => {
        cancels.push(key);
        return { isSent: true };
      },
      statuses,
      opens,
      closes,
      openIds,
      panesAnswer: null as UiPane[] | null,
      shown: () => true,
      panes: async (): Promise<readonly UiPane[]> =>
        engine.ui.panesAnswer?.map((p) => ({ ...p })) ??
        [...openIds].map((id) => ({ id, title: id, isShown: engine.ui.shown(), isFocused: false, isPlaced: true })),
      presses,
      press: (key: string) => {
        const fn = presses.get(key);
        if (!fn) throw new Error(`fakeEngine: no Button with key ${key}`);
        fn();
      },
      notice: () => {},
      invalidate: (event: string) => {
        invalidates[event] = (invalidates[event] ?? 0) + 1;
        if (event === 'ui.render') for (const fn of renderListeners) fn();
      },
      renderListeners,
      blits,
      blitAnswer,
      blit: async (args: UiBlitArgs): Promise<UiBlitResult> => {
        blits.push(args);
        return { ...blitAnswer };
      },
      copies,
      copyAnswer,
      copy: async ({ text }: UiCopyArgs): Promise<UiCopyResult> => {
        copies.push(text);
        return { ...copyAnswer.current };
      },
      places,
      place: async ({ id }: { id: string }) => {
        places.push(id);
        return { isPlaced: true as const, requestId: `placed-${id}` };
      },
      views,
      viewAnswer,
      view: async (view: SiteView): Promise<UiViewResult> => {
        views.push({ ...view });
        return { ...viewAnswer };
      },
      // 2.1.333 widened the input to a plugin's own site (`{ surface, plugin,
      // component }`); the fake reads only `surface`.
      resolve: <E extends { surface: ResolveInput['surface'] }>(e: E): Elements[E['surface']] => {
        const table = e.surface === 'terminal' ? elements : fakeElements(presses, e.surface);
        return table as unknown as Elements[E['surface']];
      },
      log: (text: string) => {
        logs.push(text);
      },
      ask: () => Promise.reject(new Error('fakeEngine: ui.ask is not scripted')),
      // `undefined` (2.1.333) removes a keyed bar line; the pane never sends it.
      toast: (text: string | undefined) => {
        if (text !== undefined) toasts.push(text);
      },
      status: (text: string | undefined) => {
        statuses.push(text);
      },
      open: async (pane: PaneOpenArgs) => {
        opens.push({ ...pane });
        openIds.add(pane.id);
        return { isPlaced: true };
      },
      close: async (pane: PaneCloseArgs) => {
        closes.push({ ...pane });
        openIds.delete(pane.id);
      },
    },
    agent: {
      scripted: agentLimits,
      live,
      list: async () => live.map((a) => ({ ...a })),
      limits: async () => ({ ...agentLimits }),
    },
    session: {
      scripted,
      messages: async () => [],
      cwd: async () => scripted.cwd,
      // The project root: the session's directory here.
      root: async () => scripted.cwd,
      model: async () => scripted.model,
      turns: async () => scripted.turns,
      id: async () => scripted.id,
      info: async () => JSON.parse(JSON.stringify(scripted.info)) as SessionInfo,
      repo: async () => null,
      surfaces: async () => ['terminal'] as const,
      surface: async () => 'terminal' as const,
      usage: async () => JSON.parse(JSON.stringify(scripted.usage)) as SessionUsage,
    },
    command: {
      registered,
      list: async () => [],
      register: async (command: CommandSpec) => {
        registered.push(command);
        return undefined as never;
      },
    },
    fs: {
      files,
      // Overloaded since 2.1.278: text by default, `{ base64 }` under
      // `{ as: "bytes" }`. The fake keeps text and encodes on demand; the cast
      // is how one arrow function stands in for the overload set.
      read: (async (path: string, options?: FsReadOptions) => {
        const text = files.get(path);
        if (text === undefined) throw new Error(`ENOENT: ${path}`);
        return options?.as === 'bytes' ? { base64: btoa(text) } : text;
      }) as FsReadCall,
      // Overloaded since 2.1.333: a third `StoreCondition` argument makes it
      // conditional. The pane writes text unconditionally; the cast as for read.
      write: (async (path: string, text: string) => {
        files.set(path, text);
      }) as EngineInterface['fs']['write'],
      list: async (path = '') =>
        [...files.keys()].filter((p) => p.startsWith(path)).map((p) => ({ name: p, kind: 'file' }) as never),
      exists: async (path: string) => files.has(path),
      stat: async (path: string) => {
        const text = files.get(path);
        if (text === undefined) throw new Error(`ENOENT: ${path}`);
        return { size: text.length, kind: 'file' } as never;
      },
      ancestors: async () => [],
    },
    store: {
      map: storeMap,
      // Overloaded since 2.1.333 (StoreCondition); the pane makes only the
      // unconditional calls, so one arrow each, cast as fs.read's is.
      get: (async (key: string) => storeMap.get(key)) as StoreGetCall,
      set: (async (key: string, value: unknown) => {
        storeMap.set(key, JSON.parse(JSON.stringify(value)));
      }) as StoreSetCall,
      delete: (async (key: string) => {
        storeMap.delete(key);
      }) as StoreDeleteCall,
      keys: async () => [...storeMap.keys()],
    },
    clock: {
      // A Promise, as Claude Code answers it since 2.1.271 (`clock.now` is a
      // host event; issue #3): the value is the manual clock's at the call.
      now: () => Promise.resolve(now),
      sleep: (ms: number) => new Promise<void>((resolve) => arm(ms, resolve, false)),
      after: (ms: number, fn: () => void) => arm(ms, fn, false),
      every: (ms: number, fn: () => void) => arm(ms, fn, true),
      tick,
      pending: () => timers.filter((t) => !t.cancelled).length,
    },
    children: opts.children === undefined ? undefined : { opened },
    process: {
      calls,
      script,
      ...(opts.children === undefined ? {} : childCalls(opts.children, opened)),
      run: async (argv: readonly string[]) => {
        calls.push([...argv]);
        const key = argv.join(' ');
        // A script for `cctop query overview` answers it at any `--max-turns`
        // (the pane derives it from its width) unless one names the count.
        const answer = script[key] ?? script[key.replace(/ --max-turns \d+$/, '')];
        if (answer === undefined) throw new Error(`fakeEngine: no script for process.run: ${key}`);
        if (answer instanceof Error) throw answer;
        if (typeof answer === 'function') return answer();
        return answer;
      },
    },
    wasm: {
      compiles,
      compile: async (source: string | ArrayBuffer | ArrayBufferView): Promise<WebAssembly.Module> => {
        compiles.push(String(source));
        if (opts.wasm === 'fail') throw new Error('CompileError: WebAssembly.Module(): expected magic word');
        return chartsModule();
      },
    },
    prompt: {
      fills,
      fillModes: [] as string[],
      typedAfterRead: null as string | null,
      filled: true,
      draft: '',
      readFails: false,
      read: async (): Promise<PromptBox> => {
        if (engine.prompt.readFails) throw new Error('fakeEngine: prompt.read failed');
        const box = { text: engine.prompt.draft, cursor: engine.prompt.draft.length };
        if (engine.prompt.typedAfterRead !== null) {
          engine.prompt.draft = engine.prompt.typedAfterRead;
          engine.prompt.typedAfterRead = null; // typed once
        }
        return box;
      },
      // The return type is spelled so the body may read `engine` back (a
      // literal under `satisfies` cannot otherwise name itself). Since 2.1.278
      // the result carries the box after the fill and the cursor (PromptFilled).
      fill: async ({ text, mode }: PromptFillArgs): Promise<PromptFilled> => {
        fills.push(text);
        engine.prompt.fillModes.push(mode ?? 'replace');
        const isFilled = engine.prompt.filled;
        // `insert` is at the cursor, which the fake keeps at the end: the same as `append`.
        if (isFilled) engine.prompt.draft = (mode ?? 'replace') === 'replace' ? text : engine.prompt.draft + text;
        const box = engine.prompt.draft;
        return { isFilled, text: isFilled ? box : '', cursor: isFilled ? box.length : 0 };
      },
      submit: async () => {
        throw new Error('fakeEngine: prompt.submit is never called by cctop');
      },
    },
    state: {
      values: stateValues,
      fail: false,
      gets: stateGets,
      hold: null,
      get: (async (ref: { plugin: string; key: string }) => {
        stateGets.push(`${ref.plugin}/${ref.key}`);
        if (engine.state.hold !== null) await engine.state.hold;
        if (engine.state.fail) throw new Error('fakeEngine: state.get failed');
        return { value: stateValues.get(`${ref.plugin}/${ref.key}`), version: 0 };
      }) as unknown as EngineInterface['state']['get'],
    },
    config: {
      theme: 'dark' as string | undefined,
      fail: false,
      lists: 0,
      list: async (): Promise<ConfigRow[]> => {
        engine.config.lists += 1;
        if (engine.config.fail) throw new Error('fakeEngine: config.list failed');
        const row = (key: string, value: ConfigRow['value']): ConfigRow => ({ key, label: key, kind: 'choice', value, provider: { plugin: 'engine', tier: 'core' }, isLocked: false });
        return [row('verbose', false), ...(engine.config.theme === undefined ? [] : [row('theme', engine.config.theme)])];
      },
    },
    settings: {
      values: {} as Record<string, unknown>,
      fail: false,
      reads: [] as string[],
      read: (async (args?: { key?: string }) => {
        engine.settings.reads.push(args?.key ?? '');
        if (engine.settings.fail) throw new Error('fakeEngine: settings.read failed');
        return args?.key === undefined ? { ...engine.settings.values } : engine.settings.values[args.key];
      }) as unknown as EngineInterface['settings']['read'],
    },
    env: {
      values: env,
      get: async (name: string) => env[name],
      set: async (name: string, value: string | undefined) => {
        if (value === undefined) delete env[name];
        else env[name] = value;
        return {};
      },
    },
  } satisfies Implemented & FakeExtras;
  // The nouns the fake leaves out (`model`, `tool`, `http`, ...) are what the
  // cast covers; the methods it has were checked above.
  return engine as unknown as FakeEngine;
}

// One `on(...)` call as the module made it.
export type Registration = {
  event: string;
  matcher: Record<string, unknown> | undefined;
  handler: AnyHandler;
  catchHandler?: AnyHandler;
};

type AnyHandler = ($: EngineInterface, e: unknown, next: unknown) => unknown;

// Whether a pattern (`tool.call`, `tool.*`, `*`, `!tool.call`) selects an event.
function selects(pattern: string, event: string): boolean {
  if (pattern === '*') return true;
  if (pattern.startsWith('!')) return !selects(pattern.slice(1), event);
  if (pattern.endsWith('.*')) return event.startsWith(pattern.slice(0, -1));
  return pattern === event;
}

function matchOne(m: unknown, v: unknown): boolean {
  if (m instanceof RegExp) return typeof v === 'string' && m.test(v);
  if (Array.isArray(m)) return m.some((one) => matchOne(one, v));
  if (m !== null && typeof m === 'object') return matches(m as Record<string, unknown>, v);
  return m === v;
}

/** The most `Image` source Claude Code takes in one tree, decoded (the d.ts `ImageSource`); spelled out here, so a wrong constant in the plugin is caught. */
const IMAGE_SOURCE_LIMIT = 2097152;

/** The decoded bytes of every `Image` PNG in a tree. */
export function imageBytes(node: RenderNode | undefined): number {
  if (node === undefined || typeof node === 'string' || node.type === 'engine') return 0;
  const { type, props, children } = node as { type: string; props?: Props; children?: RenderNode[] };
  const png = type === 'Image' ? (props?.source as { png?: string } | undefined)?.png : undefined;
  return (children ?? []).reduce((sum, c) => sum + imageBytes(c), png === undefined ? 0 : Buffer.from(png, 'base64').length);
}

function matches(matcher: Record<string, unknown> | undefined, e: unknown): boolean {
  if (matcher === undefined) return true;
  if (e === null || typeof e !== 'object') return false;
  const obj = e as Record<string, unknown>;
  return Object.entries(matcher).every(([k, m]) => matchOne(m, obj[k]));
}

function unsupported(name: string): () => never {
  return () => {
    throw new Error(`fakeOn: next.${name} is not supported by the harness`);
  };
}

// The `next` a dispatched hook receives; `inner` runs the rest of the chain.
function makeNext(event: string, inner: (e: unknown) => Promise<unknown>, caught?: { error: HookFailure; called: boolean }) {
  return Object.assign(inner, {
    event,
    to: unsupported('to'),
    signal: new AbortController().signal,
    is: (pattern: string, e: unknown) => {
      void e;
      return pattern !== '';
    },
    ...(caught ?? {}),
  });
}

// The surface `fakeOn` stands in for: after every `ui.render` invalidate it
// asks each open pane for its tree at `columns`, the way the engine's dock
// (or inline band) does — unless `hidden`, which is the engine with the
// /diff panel holding the dock: the pane stays open, nothing draws it.
export type FakeSurface = {
  /** The whole screen's width (`e.viewport.columns`). */
  columns: number;
  rows?: number;
  placement?: 'dock' | 'inline' | 'widget' | 'full';
  /** The pane body's width; defaults to `columns`. */
  bodyColumns?: number;
  hidden?: boolean;
};

export function fakeOn($: FakeEngine = fakeEngine(), opts: { surface?: FakeSurface; unknown?: string[] } = {}) {
  const registrations: Registration[] = [];
  const surface = opts.surface;
  if (surface !== undefined) {
    $.ui.shown = () => !surface.hidden;
    $.ui.renderListeners.push(() => {
      if (surface.hidden) return;
      // The engine draws on its next frame, after the invalidating hook ran.
      setTimeout(() => {
        for (const id of $.ui.openIds) {
          void dispatch('ui.render', paneRender(id, surface.columns, surface)).catch(() => undefined);
        }
      }, 0);
    });
  }
  const on = ((event: string, a: unknown, b?: unknown) => {
    // A name this Claude Code does not know refuses the whole module.
    if (opts.unknown?.includes(event)) throw new Error(`fakeOn: no event named ${event}`);
    const reg: Registration =
      typeof a === 'function'
        ? { event, matcher: undefined, handler: a as AnyHandler }
        : { event, matcher: a as Record<string, unknown>, handler: b as AnyHandler };
    registrations.push(reg);
    return {
      catch: (handler: AnyHandler) => {
        reg.catchHandler = handler;
      },
    };
  }) as unknown as On;

  // Runs the registered hooks that select `event` and match `e` as a chain,
  // outermost first; the innermost `next(e)` ends in `core(e)`. A hook that
  // throws is replayed through its `.catch` handler, if it set one.
  async function dispatch<R = unknown>(
    event: string,
    e: unknown,
    core: (e: never) => unknown = () => undefined,
  ): Promise<R> {
    const chain = registrations.filter((r) => selects(r.event, event) && matches(r.matcher, e));
    const run = async (i: number, input: unknown): Promise<unknown> => {
      if (i >= chain.length) return core(input as never);
      const reg = chain[i];
      let called = false;
      let settled: Promise<unknown> | undefined;
      const inner = (e2: unknown) => {
        called = true;
        settled = run(i + 1, e2);
        return settled;
      };
      try {
        const out = await reg.handler($, input, makeNext(event, inner));
        // Claude Code refuses the whole tree; the hook's `.catch` answers, as for a throw.
        if (event === 'ui.render' && imageBytes(out as RenderNode | undefined) > IMAGE_SOURCE_LIMIT) {
          throw new Error(`returned a tree Pane refuses: more than ${IMAGE_SOURCE_LIMIT} bytes of Image source in one tree`);
        }
        return out;
      } catch (err) {
        if (!reg.catchHandler) throw err;
        const error: HookFailure = {
          kind: 'throw',
          message: err instanceof Error ? err.message : String(err),
          budget: 1000,
        };
        // Replay-safe: a `next(e)` the hook already made is answered again.
        const replay = (e2: unknown) => settled ?? inner(e2);
        return await reg.catchHandler($, input, makeNext(event, replay, { error, called }));
      }
    };
    return (await run(0, e)) as R;
  }

  // A streaming event (`turn.step`) through its hooks, as Claude Code runs it:
  // each hook is an async generator, `next(e)` the stream of everything
  // beneath (with `.result`), the innermost one yielding `chunks` and
  // returning `result`. Drains the outermost stream; returns what left it.
  async function dispatchStream<R = unknown>(event: string, e: unknown, chunks: unknown[], result: unknown): Promise<{ yielded: unknown[]; result: R }> {
    const chain = registrations.filter((r) => selects(r.event, event) && matches(r.matcher, e));
    type Stream = AsyncGenerator<unknown, unknown> & { result: Promise<unknown> };
    // `done` hears the result the moment the stream returns it.
    const stream = (body: AsyncGenerator<unknown, unknown>, fallback: () => unknown, done: (v: unknown) => void): Stream => {
      let resolve: (v: unknown) => void = () => {};
      const settled = new Promise<unknown>((r) => (resolve = r));
      const wrapped = (async function* () {
        const v = yield* body;
        // A hook that returns nothing lets its last `next(e)`'s result stand.
        const out = v === undefined ? fallback() : v;
        done(out);
        resolve(out);
        return out;
      })();
      return Object.assign(wrapped, { result: settled });
    };
    const run = (i: number, input: unknown, done: (v: unknown) => void): Stream => {
      if (i >= chain.length) {
        const core = (async function* () {
          for (const c of chunks) yield c;
          return result;
        })();
        return stream(core, () => result, done);
      }
      const reg = chain[i];
      let last: unknown;
      const inner = (e2: unknown): Stream => run(i + 1, e2, (v) => (last = v));
      const body = reg.handler($, input, makeNext(event, inner as never)) as AsyncGenerator<unknown, unknown>;
      return stream(body, () => last, done);
    };
    const outer = run(0, e, () => undefined);
    const yielded: unknown[] = [];
    let step = await outer.next();
    while (!step.done) {
      yielded.push(step.value);
      step = await outer.next();
    }
    return { yielded, result: step.value as R };
  }

  return { on, dispatch, dispatchStream, registrations, $ };
}

// A `ui.render` event for the `Pane` component, as the terminal surface sends
// it for pane `id` at `columns` wide.
export function paneRender(
  id: string,
  columns: number,
  extra: {
    rows?: number;
    placement?: 'dock' | 'inline' | 'widget' | 'full';
    isFocused?: boolean;
    title?: string;
    /** Cells across the pane body; defaults to `columns` (the whole screen). */
    bodyColumns?: number;
    /** The view in force (`agentId` of the agent shown); default the main conversation. */
    view?: SiteView;
    /** The terminal's own rows; default as many as the pane's. */
    screenRows?: number;
    /** Where it is drawn; default the terminal. */
    surface?: RenderSurface;
  } = {},
): RenderInput<'Pane', 'terminal'> {
  const rows = extra.rows ?? 40;
  return {
    // Typed as the terminal's: a test asks what comes back, not what goes in.
    surface: (extra.surface ?? 'terminal') as 'terminal',
    component: 'Pane',
    requestId: id,
    viewport: { columns, rows: extra.screenRows ?? rows },
    props: {
      title: extra.title ?? id,
      isFocused: extra.isFocused ?? false,
      bodyColumns: extra.bodyColumns ?? columns,
      placement: extra.placement ?? 'dock',
      scroll: { offset: 0, bodyRows: rows },
      // The main conversation in view (2.1.272: `agentId` names an agent's).
      view: extra.view ?? {},
    },
  };
}

// A `ui.render` event for a `Placed` row `id` of `plugin`, as the terminal sends it.
export function placedRender(id: string, columns: number, plugin = 'cctop'): RenderInput<'Placed', 'terminal'> {
  return { surface: 'terminal', component: 'Placed', requestId: `placed-${id}`, viewport: { columns, rows: 40 }, props: { id, plugin } };
}
