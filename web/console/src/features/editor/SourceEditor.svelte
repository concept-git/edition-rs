<script lang="ts">
  import { untrack } from "svelte";
  import { EditorView, basicSetup } from "codemirror";
  import { markdown } from "@codemirror/lang-markdown";
  import { html } from "@codemirror/lang-html";
  import { json } from "@codemirror/lang-json";
  let {
    value,
    format,
    onchange,
  }: { value: string; format: string; onchange: (value: string) => void } =
    $props();
  function attach(element: HTMLElement) {
    const editor = untrack(
      () =>
        new EditorView({
          parent: element,
          doc: value,
          extensions: [
            basicSetup,
            EditorView.lineWrapping,
            format === "html"
              ? html()
              : format === "json"
                ? json()
                : markdown(),
            EditorView.contentAttributes.of({ "aria-label": "源码编辑器" }),
            EditorView.updateListener.of((update) => {
              if (update.docChanged) onchange(update.state.doc.toString());
            }),
          ],
        }),
    );
    return () => editor.destroy();
  }
</script>

<div class="source-editor" {@attach attach}></div>
