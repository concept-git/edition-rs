<script lang="ts">
  import { untrack } from "svelte";
  import type {
    ContentFormat,
    EditorPort,
    EditorCommand,
    EditorFactory,
  } from "./port";
  import { createRichEditor } from "./tiptap";
  import SourceEditor from "./SourceEditor.svelte";
  let {
    value,
    format,
    onchange,
    factory = createRichEditor,
  }: {
    value: string;
    format: ContentFormat;
    onchange: (v: string) => void;
    factory?: EditorFactory;
  } = $props();
  let mode = $state<"source" | "visual">("source");
  let editor: EditorPort | undefined;
  const commands: [EditorCommand, string][] = [
    ["bold", "粗体"],
    ["italic", "斜体"],
    ["heading", "标题"],
    ["bulletList", "列表"],
    ["orderedList", "编号"],
    ["blockquote", "引用"],
    ["codeBlock", "代码"],
    ["table", "表格"],
    ["undo", "撤销"],
    ["redo", "重做"],
  ];
  function attach(element: HTMLElement) {
    editor = untrack(() => factory(element, value, format, onchange));
    return () => {
      editor?.destroy();
      editor = undefined;
    };
  }
</script>

<div class="editor-frame">
  <div class="editor-toolbar">
    <span class="muted">{format.toUpperCase()}</span>
    <div class="spacer"></div>
    <button
      type="button"
      class:active={mode === "source"}
      onclick={() => (mode = "source")}
    >
      源码
    </button>
    <button
      type="button"
      disabled={format === "text"}
      class:active={mode === "visual"}
      onclick={() => (mode = "visual")}
    >
      可视化
    </button>
  </div>
  {#if mode === "visual" && format !== "text"}
    <div class="editor-toolbar" aria-label="格式工具">
      {#each commands as [command, label] (command)}<button
          type="button"
          onclick={() => editor?.command(command)}
        >
          {label}
        </button>{/each}
    </div>
    <div class="rich-editor" {@attach attach}></div>
  {:else}<SourceEditor {value} {format} {onchange} />{/if}
</div>
