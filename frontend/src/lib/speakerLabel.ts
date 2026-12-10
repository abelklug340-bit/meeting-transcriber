/** Human label for a transcript segment's audio channel. */
export function speakerLabel(speaker?: string | null): string | null {
  if (speaker === 'mic') return 'You';
  if (speaker === 'system') return 'Them';
  return null;
}

/** "You: " / "Them: " prefix for plain-text transcripts, or "" when unknown. */
export function speakerPrefix(speaker?: string | null): string {
  const label = speakerLabel(speaker);
  return label ? `${label}: ` : '';
}
