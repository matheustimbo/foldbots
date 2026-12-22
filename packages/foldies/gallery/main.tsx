import { StrictMode, useEffect, useRef, useState, type CSSProperties, type ReactElement } from 'react';
import { createRoot } from 'react-dom/client';
import {
  boredom,
  composerEdit,
  emptyComposer,
  Foldie,
  FoldieStack,
  isLongPaste,
  isThanks,
  lookCount,
  lookParts,
  mentionedNames,
  modifierKeys,
  paintHex,
  ptBR,
  reactionKeys,
  stateKeys,
  type FoldieHandle,
  type FoldieLook,
  type FoldieState,
  type Modifier,
  type StackBot,
  type Temperament,
} from '../src/index.ts';
import { defaultScheduler, systemReducedMotion } from '../src/scheduler.ts';
import { galleryPtBR as copy } from '../src/strings.pt-BR.ts';

interface Bot {
  readonly name: string;
  readonly look: FoldieLook;
}
const bot = (name: string, shape: FoldieLook['shape'], paint: FoldieLook['paint'], eyes: FoldieLook['eyes'], mouth: FoldieLook['mouth'], cheek: FoldieLook['cheek'], temperament: Temperament): Bot => ({
  name,
  look: { version: 2, shape, paint, eyes, mouth, cheek, temperament },
});

const family: readonly Bot[] = [
  bot('Íris', 'drop', 'iris', 'round', 'smile', 'glasses', 'shy'),
  bot('Bento', 'ears', 'peach', 'round', 'smile', 'spot', 'calm'),
  bot('Coral', 'arch', 'mint', 'moon', 'smirk', 'plain', 'curious'),
  bot('Pipa', 'kite', 'sky', 'oval', 'smile', 'plain', 'lively'),
  bot('Musgo', 'pebble', 'leaf', 'line', 'none', 'plain', 'calm'),
  bot('Vega', 'tent', 'sun', 'oval', 'none', 'plain', 'curious'),
  bot('Tomé', 'sheet', 'pitanga', 'block', 'smile', 'brows', 'lively'),
  bot('Nina', 'loaf', 'sand', 'wide', 'smirk', 'band', 'calm'),
];
const byTemperament: readonly Bot[] = [family[1]!, family[0]!, family[3]!, family[5]!];
const bento = family[1]!;
const sizes = [22, 24, 36, 40, 42, 46, 52, 76, 182, 200] as const;
const matrixSizes = [42, 76, 182] as const;
const catalogueSizes = [42, 104] as const;

/** The app's three themes: the list's background, its sheets, and the text on them. */
const themes = {
  dark: { scheme: 'only dark', bg: '#17151B', card: '#25212D', line: '#3B3547', text: '#ECEAE6', muted: '#BDB9C1', accent: '#BDE384' },
  blue: { scheme: 'only dark', bg: '#0F1521', card: '#1B2537', line: '#33415B', text: '#FFFDF3', muted: '#B6C3DB', accent: '#A9C0FF' },
  light: { scheme: 'only light', bg: '#EAEBEE', card: '#FFFFFF', line: '#DDE0E5', text: '#1B1C20', muted: '#50545D', accent: '#1B1C20' },
} as const;
type Theme = keyof typeof themes;
const themeKeys = Object.keys(themes) as Theme[];
const themeStyle = (theme: Theme): Record<string, string> => {
  const { scheme, ...values } = themes[theme];
  return { colorScheme: scheme, ...Object.fromEntries(Object.entries(values).map(([k, v]) => [`--${k}`, v])) };
};

const params = new URLSearchParams(location.search);
const only = params.get('only');

function useReduced(): { reduced: boolean; system: boolean; forced: boolean; setForced: (v: boolean) => void } {
  const [system, setSystem] = useState(systemReducedMotion.get());
  const [forced, setForced] = useState(params.has('reduced'));
  useEffect(() => systemReducedMotion.subscribe(() => setSystem(systemReducedMotion.get())), []);
  return { reduced: system || forced, system, forced, setForced };
}

function Chip(props: { pressed?: boolean; onClick: () => void; children: string }): ReactElement {
  return (
    <button className="chip" aria-pressed={props.pressed ?? false} onClick={props.onClick}>
      {props.children}
    </button>
  );
}

function Featured({ reduced }: { reduced: boolean }): ReactElement {
  const [pick, setPick] = useState(0);
  const [state, setState] = useState<FoldieState>('idle');
  const [held, setHeld] = useState<Modifier[]>([]);
  const [typing, setTyping] = useState(false);
  const [boredMods, setBoredMods] = useState<Modifier[]>([]);
  const [text, setText] = useState('');
  const memory = useRef(emptyComposer);
  const pause = useRef<ReturnType<typeof setTimeout>>(undefined);
  const lastInput = useRef(performance.now());
  const ref = useRef<FoldieHandle>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const current = byTemperament[pick]!;

  const poke = () => {
    if (boredMods.includes('asleep') || boredMods.includes('drowsy')) ref.current?.react('wake', { force: true });
    setBoredMods([]);
    lastInput.current = performance.now();
  };

  useEffect(() => {
    const id = setInterval(() => {
      if (state !== 'idle') return;
      const stage = boredom(performance.now() - lastInput.current, current.look.temperament, 'demo');
      if (stage === 'seek') ref.current?.react('seek');
      setBoredMods(stage === 'asleep' ? ['asleep'] : stage === 'drowsy' ? ['drowsy'] : []);
    }, 1000);
    return () => clearInterval(id);
  }, [state, current.look.temperament]);

  const caret = () => {
    const el = inputRef.current;
    if (!el) return null;
    const r = el.getBoundingClientRect();
    return { x: r.left + Math.min(r.width - 4, 9 * el.value.length), y: r.top + r.height / 2 };
  };

  const onType = (value: string) => {
    poke();
    const { reactions, memory: next } = composerEdit(memory.current, value);
    memory.current = next;
    for (const r of reactions) ref.current?.react(r, { force: true });
    if (mentionedNames(value, [current.name]).length) ref.current?.react('mentioned');
    setText(value);
    setTyping(true);
    ref.current?.lookAt(caret, 1500);
    clearTimeout(pause.current);
    pause.current = setTimeout(() => {
      setTyping(false);
      if (value.trim()) ref.current?.react('typingPause');
    }, 900);
  };

  const send = () => {
    if (!text.trim()) return;
    ref.current?.react('received', { force: true });
    if (isThanks(text)) setTimeout(() => ref.current?.react('thanked'), 250);
    setText('');
    memory.current = emptyComposer;
    setTyping(false);
  };

  const modifiers = [...held, ...boredMods, ...(typing ? (['typing'] as const) : [])];
  return (
    <section>
      <h2>{copy.featured}</h2>
      <div className="stage">
        <div>
          <div className="bigwrap" onPointerDown={poke}>
            <Foldie ref={ref} look={current.look} state={state} name={current.name} size={200} modifiers={modifiers} reducedMotion={reduced} />
          </div>
          <div className="chips" style={{ justifyContent: 'center' }}>
            {byTemperament.map((b, i) => (
              <Chip key={b.name} pressed={i === pick} onClick={() => setPick(i)}>
                {`${b.name} · ${ptBR.temperaments[b.look.temperament].name}`}
              </Chip>
            ))}
          </div>
        </div>
        <div>
          <form
            className="composer"
            onSubmit={e => {
              e.preventDefault();
              send();
            }}
          >
            <input
              ref={inputRef}
              value={text}
              placeholder={`${copy.composer} ${current.name}`}
              aria-label={`${copy.composer} ${current.name}`}
              onChange={e => onType(e.target.value)}
              onPaste={e => {
                if (isLongPaste(e.clipboardData.getData('text'))) ref.current?.react('pastedLong', { force: true });
              }}
            />
            <button type="button" className="chip" onClick={() => ref.current?.react('attached', { force: true })}>
              {copy.attach}
            </button>
            <button type="submit" className="chip">
              {copy.send}
            </button>
          </form>
          <h3>{copy.states}</h3>
          <div className="chips">
            {stateKeys.map(s => (
              <Chip key={s} pressed={s === state} onClick={() => setState(s)}>
                {ptBR.states[s].name}
              </Chip>
            ))}
          </div>
          <p className="sub" style={{ marginTop: 8 }}>{ptBR.states[state].trigger}</p>
          <h3>{copy.reactions}</h3>
          <p className="sub">{copy.reactionsHint}</p>
          <div className="chips">
            {reactionKeys.map(r => (
              <Chip key={r} onClick={() => ref.current?.react(r, { force: true })}>
                {ptBR.reactions[r].name}
              </Chip>
            ))}
          </div>
          <h3>{copy.modifiers}</h3>
          <p className="sub">{copy.modifiersHint}</p>
          <div className="chips">
            {modifierKeys
              .filter(m => !m.startsWith('petting') || m === 'petting')
              .map(m => (
                <Chip key={m} pressed={held.includes(m)} onClick={() => setHeld(h => (h.includes(m) ? h.filter(x => x !== m) : [...h, m]))}>
                  {ptBR.modifiers[m].name}
                </Chip>
              ))}
          </div>
        </div>
      </div>
    </section>
  );
}

function Matrix({ reduced }: { reduced: boolean }): ReactElement {
  const enter = params.get('enter') as FoldieState | null;
  const [entered, setEntered] = useState(enter === null);
  useEffect(() => {
    (window as unknown as { __enter: () => void }).__enter = () => setEntered(true);
  }, []);
  const shown = (s: FoldieState): FoldieState => (entered || !enter ? s : enter);
  return (
    <section id="matrix">
      <h2>{copy.statesBySize}</h2>
      {byTemperament.map(b => (
        <div key={b.name} className="card" style={{ marginBottom: 12, overflowX: 'auto' }} data-capture={`matrix-${b.look.temperament}`}>
          <h3 style={{ marginTop: 0 }}>{`${b.name} · ${ptBR.temperaments[b.look.temperament].name}`}</h3>
          <table className="matrix">
            <thead>
              <tr>
                <th />
                {stateKeys.map(s => (
                  <th key={s}>{ptBR.states[s].name}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {matrixSizes.map(size => (
                <tr key={size}>
                  <th className="mono">{`${size} px`}</th>
                  {stateKeys.map(s => (
                    <td key={s}>
                      <Foldie look={b.look} state={shown(s)} name={b.name} size={size} reducedMotion={reduced} attention="none" gestures="none" />
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ))}
    </section>
  );
}

function Study({ reduced }: { reduced: boolean }): ReactElement {
  return (
    <section className="row">
      {stateKeys.map(s => (
        <div key={s} className="cell" data-capture={`study-${s}`} style={{ width: 240, height: 250, justifyContent: 'center' }}>
          <Foldie look={bento.look} state={s} name={bento.name} size={200} reducedMotion={reduced} attention="none" gestures="none" />
        </div>
      ))}
    </section>
  );
}

function Small(): ReactElement {
  return (
    <section>
      <h2>{copy.small}</h2>
      <p className="sub">{copy.smallHint}</p>
      {[22, 24].map(size => (
        <div key={size} className="card" style={{ marginBottom: 12 }} data-capture={`small-${size}`}>
          <table className="matrix">
            <thead>
              <tr>
                <th className="mono">{`${size} px`}</th>
                {stateKeys.map(s => (
                  <th key={s}>{ptBR.states[s].name}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {family.map(b => (
                <tr key={b.name}>
                  <th>{b.name}</th>
                  {stateKeys.map(s => (
                    <td key={s}>
                      <Foldie look={b.look} state={s} name={b.name} size={size} reducedMotion attention="none" gestures="none" />
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ))}
    </section>
  );
}

function Sizes({ reduced }: { reduced: boolean }): ReactElement {
  return (
    <section>
      <h2>{copy.sizes}</h2>
      <div className="card row" style={{ gap: 20 }}>
        {sizes.map(size => (
          <div className="cell" key={size}>
            <Foldie look={bento.look} state="awaitingApproval" name={bento.name} size={size} reducedMotion={reduced} />
            <span className="mono">{`${size} px`}</span>
            <span>{copy.sizeUse[size]}</span>
          </div>
        ))}
      </div>
    </section>
  );
}

function Parts({ reduced }: { reduced: boolean }): ReactElement {
  const rows = (['shape', 'paint', 'eyes', 'mouth', 'cheek'] as const).map(part => ({
    part,
    values: lookParts[part] as readonly string[],
  }));
  return (
    <section>
      <h2>{copy.parts}</h2>
      {rows.map(({ part, values }) => (
        <div key={part}>
          <h3>
            {ptBR.partTitles[part]} <span className="mono">{copy.options(values.length)}</span>
          </h3>
          <div className="card row">
            {values.map(value => {
              const look = { ...bento.look, [part]: value } as FoldieLook;
              const label = (ptBR.parts[part] as Record<string, string>)[value]!;
              return (
                <div className="cell" key={value}>
                  <Foldie look={look} state="idle" name={label} size={48} reducedMotion={reduced} />
                  <span style={part === 'paint' ? { color: paintHex[value as FoldieLook['paint']] } : undefined}>{label}</span>
                </div>
              );
            })}
          </div>
        </div>
      ))}
      <h3>{ptBR.partTitles.temperament}</h3>
      <div className="row">
        {lookParts.temperament.map(t => (
          <div className="temper" key={t}>
            <Foldie look={{ ...bento.look, temperament: t }} state="idle" name={ptBR.temperaments[t].name} size={40} reducedMotion={reduced} decorative />
            <div>
              <b>{ptBR.temperaments[t].name}</b>
              <span>{ptBR.temperaments[t].phrase}</span>
            </div>
          </div>
        ))}
      </div>
      <p className="mono" style={{ marginTop: 12 }}>
        {`8 × 10 × 6 × 6 × 6 × 4 = ${copy.combinations(lookCount)}`}
      </p>
    </section>
  );
}

/** Every shape in every state, and every value of every part, at list size and large, on one theme. */
function Catalogue({ theme, reduced }: { theme: Theme; reduced: boolean }): ReactElement {
  const face = (look: FoldieLook, state: FoldieState, size: number, name: string) => (
    <Foldie look={look} state={state} name={name} size={size} reducedMotion={reduced} attention="none" gestures="none" />
  );
  return (
    <div className="panel" style={themeStyle(theme) as CSSProperties} data-capture={`catalogue-${theme}`}>
      <h3 style={{ marginTop: 0 }}>{copy.themes[theme]}</h3>
      {catalogueSizes.map(size => (
        <div className="card" key={size}>
          <table className="matrix">
            <thead>
              <tr>
                <th className="mono">{`${size} px`}</th>
                {stateKeys.map(s => (
                  <th key={s}>{ptBR.states[s].name}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {family.map(b => (
                <tr key={b.name}>
                  <th>{ptBR.parts.shape[b.look.shape]}</th>
                  {stateKeys.map(s => (
                    <td key={s}>{face(b.look, s, size, b.name)}</td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ))}
      {(['paint', 'eyes', 'mouth', 'cheek'] as const).map(part => (
        <div className="card row" key={part}>
          {lookParts[part].map(value => {
            const label = (ptBR.parts[part] as Record<string, string>)[value]!;
            const look = { ...family[6]!.look, cheek: 'plain', eyes: 'oval', [part]: value } as FoldieLook;
            return (
              <div className="cell" key={value}>
                {catalogueSizes.map(size => (
                  <span key={size}>{face(look, 'idle', size, label)}</span>
                ))}
                <span>{label}</span>
              </div>
            );
          })}
        </div>
      ))}
    </div>
  );
}

function Family({ reduced, theme }: { reduced: boolean; theme: Theme }): ReactElement {
  const stripBots = (n: number): StackBot[] =>
    Array.from({ length: n }, (_, i) => {
      const b = family[i % family.length]!;
      return { id: String(i), name: b.name, look: b.look, state: i === 0 ? 'asking' : 'working' };
    });
  return (
    <section>
      <h2>{copy.family}</h2>
      <div className="card row" style={{ gap: 20 }}>
        {family.map(b => (
          <div className="cell" key={b.name}>
            <Foldie look={b.look} state="idle" name={b.name} size={78} reducedMotion={reduced} />
            <span>{b.name}</span>
            <span className="mono">{ptBR.temperaments[b.look.temperament].name}</span>
          </div>
        ))}
      </div>
      <h3>{copy.strip}</h3>
      <div className="card" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        {[1, 3, 7, 9, 120].map(n => (
          <div key={n} style={{ display: 'flex', gap: 12, alignItems: 'center' }}>
            <span className="mono" style={{ width: 64 }}>{copy.stripCount(n)}</span>
            <FoldieStack bots={stripBots(n)} background={themes[theme].card} reducedMotion={reduced} />
          </div>
        ))}
      </div>
    </section>
  );
}

const manySize = Number(params.get('size') ?? 48);
const manyStates: readonly FoldieState[] = ['idle', 'working', 'idle', 'writing', 'awaitingApproval', 'idle', 'thinking', 'done', 'idle', 'paused', 'working', 'idle', 'asking', 'idle', 'error', 'rateLimited', 'idle', 'working', 'writing', 'idle'];

function Many({ reduced }: { reduced: boolean }): ReactElement {
  const [on, setOn] = useState(only === 'many');
  const refs = useRef<(FoldieHandle | null)[]>([]);
  useEffect(() => {
    (window as unknown as { __manyReact: () => void }).__manyReact = () => refs.current.forEach(r => r?.react('tap', { force: true }));
  }, []);
  return (
    <section>
      <h2>{copy.many}</h2>
      <p className="sub">{copy.manyHint}</p>
      <div className="chips" style={{ marginBottom: 12 }}>
        <Chip pressed={on} onClick={() => setOn(v => !v)}>
          {on ? copy.hideMany : copy.showMany}
        </Chip>
      </div>
      {on ? (
        <div className="card grid50" id="many">
          {Array.from({ length: 50 }, (_, i) => {
            const b = family[i % family.length]!;
            const temperament = lookParts.temperament[i % 4]!;
            return (
              <div className="cell" key={i}>
                <Foldie
                  ref={el => {
                    refs.current[i] = el;
                  }}
                  look={{ ...b.look, temperament, paint: lookParts.paint[(i * 3) % 10]! }}
                  state={manyStates[i % manyStates.length]!}
                  name={`${b.name} ${i + 1}`}
                  size={manySize}
                  reducedMotion={reduced}
                />
                <span>{`${b.name} ${i + 1}`}</span>
              </div>
            );
          })}
        </div>
      ) : null}
    </section>
  );
}

function Gallery(): ReactElement {
  const { reduced, system, forced, setForced } = useReduced();
  const asked = params.get('theme');
  const [theme, setTheme] = useState<Theme>(themeKeys.find(t => t === asked) ?? 'dark');
  useEffect(() => {
    for (const [k, v] of Object.entries(themeStyle(theme))) document.documentElement.style.setProperty(k === 'colorScheme' ? 'color-scheme' : k, v);
  }, [theme]);
  return (
    <>
      <h1>{copy.title}</h1>
      <p className="sub">{copy.intro}</p>
      <div className="chips" style={{ alignItems: 'center' }}>
        <Chip pressed={forced} onClick={() => setForced(!forced)}>
          {`${copy.reducedMotion}: ${copy.reducedForced}`}
        </Chip>
        <span className="mono">{copy.reducedSystem(system)}</span>
        <span>{copy.theme}</span>
        {themeKeys.map(t => (
          <Chip key={t} pressed={t === theme} onClick={() => setTheme(t)}>
            {copy.themes[t]}
          </Chip>
        ))}
      </div>
      {only === 'matrix' ? <Matrix reduced={reduced} /> : null}
      {only === 'many' ? <Many reduced={reduced} /> : null}
      {only === 'study' ? <Study reduced={reduced} /> : null}
      {only === 'small' ? <Small /> : null}
      {only === 'catalogue' ? themeKeys.map(t => <Catalogue key={t} theme={t} reduced={reduced} />) : null}
      {only === null ? (
        <>
          <Featured reduced={reduced} />
          <section>
            <h2>{copy.catalogue}</h2>
            <p className="sub">{copy.catalogueHint}</p>
            <Catalogue theme={theme} reduced={reduced} />
          </section>
          <Sizes reduced={reduced} />
          <Small />
          <Parts reduced={reduced} />
          <Family reduced={reduced} theme={theme} />
          <Matrix reduced={reduced} />
          <Many reduced={reduced} />
        </>
      ) : null}
    </>
  );
}

const { clock } = defaultScheduler();
(window as unknown as { __foldies: unknown }).__foldies = { clock };
if (params.has('frozen')) clock.freeze();
if (only) document.getElementById('root')!.style.maxWidth = 'none';
createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Gallery />
  </StrictMode>,
);
