export type MatrixLayout = "grid" | "stacked";

// Sizes in rem; audio.css reads the template built by matrixColumns.
const CHANNEL_REM = 20;
const MIX_REM = 14;
const HIDDEN_REM = 8.5;

/** The send matrix needs room for the channel column and every mix column; below that each channel stacks its mixes. */
export function matrixFits(widthPx: number, visibleMixes: number, hiddenMixes: number, remPx: number): boolean {
  const rem = CHANNEL_REM + visibleMixes * MIX_REM + hiddenMixes * HIDDEN_REM;
  return widthPx >= rem * remPx;
}

export function matrixColumns(hidden: readonly boolean[]): string {
  return [`${CHANNEL_REM}rem`, ...hidden.map((h) => (h ? `${HIDDEN_REM}rem` : `minmax(${MIX_REM}rem, 1fr)`))].join(" ");
}
