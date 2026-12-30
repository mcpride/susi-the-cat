// Shared by the webviews. Texts of a project are only ever inserted as text, never as HTML.
declare function acquireVsCodeApi(): { postMessage(message: unknown): void; getState(): unknown; setState(state: unknown): void };

export const vscodeApi = acquireVsCodeApi();

type Child = Node | string;

export function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: Child[]): HTMLElementTagNameMap[K] {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...children);
  return e;
}

/**
 * `Ctrl+Z` and `Ctrl+Y` in a text field undo the typing. Without this, VS Code takes the keys and
 * undoes the last change of the document instead.
 */
export function keepUndoInFields(): void {
  document.addEventListener("keydown", (e) => {
    const field = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
    const key = e.key.toLowerCase();
    if (field && !e.target.readOnly && (e.ctrlKey || e.metaKey) && !e.altKey && (key === "z" || key === "y")) {
      e.stopPropagation();
    }
  });
}
