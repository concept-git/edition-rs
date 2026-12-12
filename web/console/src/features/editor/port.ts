export type ContentFormat = "markdown" | "html" | "text";
export type EditorCommand =
  | "bold"
  | "italic"
  | "heading"
  | "bulletList"
  | "orderedList"
  | "blockquote"
  | "codeBlock"
  | "table"
  | "undo"
  | "redo";
export interface EditorPort {
  destroy(): void;
  command(command: EditorCommand): void;
}
export type EditorFactory = (
  element: HTMLElement,
  content: string,
  format: ContentFormat,
  change: (content: string) => void,
) => EditorPort;
