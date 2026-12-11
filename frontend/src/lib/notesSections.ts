// Reading sections out of the notes Markdown. Mirrors the rules in
// src-tauri/src/export/format.rs so the app and the exports agree.

function headingText(line: string): string | null {
  const trimmed = line.trim();
  if (trimmed.startsWith('#')) {
    const text = trimmed.replace(/^#+/, '').trim().replace(/^\*+|\*+$/g, '').trim().replace(/:$/, '').trim();
    return text || null;
  }
  if (trimmed.length > 4 && trimmed.startsWith('**') && trimmed.endsWith('**')) {
    const inner = trimmed.slice(2, -2);
    if (!inner.includes('**')) {
      const text = inner.trim().replace(/:$/, '').trim();
      return text || null;
    }
  }
  return null;
}

/** The text under a heading, up to the next heading. Null if missing or empty. */
export function extractSection(markdown: string, heading: string): string | null {
  const body: string[] = [];
  let inside = false;
  for (const line of markdown.split(/\r?\n/)) {
    const title = headingText(line);
    if (title !== null) {
      if (inside) break;
      inside = title.toLowerCase() === heading.toLowerCase();
      continue;
    }
    if (inside) body.push(line);
  }
  const text = body.join('\n').trim();
  return text || null;
}

export const FOLLOW_UP_HEADING = 'Follow-up message';
