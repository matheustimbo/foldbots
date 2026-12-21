// JSON with objects broken over lines and every array that fits kept on one line, so data and
// fixtures read and diff well. Deterministic: the same value always gives the same text.
const inline = v => {
  if (v === null || typeof v !== 'object') return JSON.stringify(v);
  if (Array.isArray(v)) return `[${v.map(inline).join(', ')}]`;
  return `{${Object.entries(v).map(([k, x]) => `${JSON.stringify(k)}: ${inline(x)}`).join(', ')}}`;
};

export function compactJson(value, indent = 2, width = 100) {
  const write = (v, depth) => {
    if (v === null || typeof v !== 'object') return JSON.stringify(v);
    const pad = ' '.repeat(indent * (depth + 1));
    const end = ' '.repeat(indent * depth);
    if (Array.isArray(v)) {
      const flat = inline(v);
      if (flat.length + indent * depth <= width) return flat;
      return `[\n${v.map(x => pad + write(x, depth + 1)).join(',\n')}\n${end}]`;
    }
    const entries = Object.entries(v);
    if (!entries.length) return '{}';
    return `{\n${entries.map(([k, x]) => `${pad}${JSON.stringify(k)}: ${write(x, depth + 1)}`).join(',\n')}\n${end}}`;
  };
  return write(value, 0);
}
