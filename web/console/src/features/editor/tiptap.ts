import { Editor } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { Markdown } from "@tiptap/markdown";
import { TableKit } from "@tiptap/extension-table";
import Image from "@tiptap/extension-image";
import TaskList from "@tiptap/extension-task-list";
import TaskItem from "@tiptap/extension-task-item";
import DOMPurify from "dompurify";
import type { EditorFactory } from "./port";
export const createRichEditor: EditorFactory = (
  element,
  content,
  format,
  change,
) => {
  const editor = new Editor({
    element,
    extensions: [
      StarterKit,
      Markdown,
      TableKit,
      Image,
      TaskList,
      TaskItem.configure({ nested: true }),
    ],
    content: format === "html" ? DOMPurify.sanitize(content) : content,
    contentType: format === "markdown" ? "markdown" : "html",
    editorProps: {
      attributes: {
        "aria-label": "页面正文",
        role: "textbox",
        "aria-multiline": "true",
      },
    },
    onUpdate: ({ editor }) =>
      change(format === "markdown" ? editor.getMarkdown() : editor.getHTML()),
  });
  return {
    destroy: () => editor.destroy(),
    command(command) {
      const chain = editor.chain().focus();
      switch (command) {
        case "bold":
          chain.toggleBold().run();
          break;
        case "italic":
          chain.toggleItalic().run();
          break;
        case "heading":
          chain.toggleHeading({ level: 2 }).run();
          break;
        case "bulletList":
          chain.toggleBulletList().run();
          break;
        case "orderedList":
          chain.toggleOrderedList().run();
          break;
        case "blockquote":
          chain.toggleBlockquote().run();
          break;
        case "codeBlock":
          chain.toggleCodeBlock().run();
          break;
        case "table":
          chain.insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run();
          break;
        case "undo":
          chain.undo().run();
          break;
        case "redo":
          chain.redo().run();
          break;
      }
    },
  };
};
