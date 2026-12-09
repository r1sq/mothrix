// SPDX-License-Identifier: MPL-2.0
//
// The message box as the composer uses it: what it does to the text
// (`Box`), from an `Input` on the iPhone, whose own spell checking marks
// words, and from a `RichEditor` of plain paragraphs on the desktop, which
// underlines in the text what the engine found (misspelled words in red,
// LanguageTool's findings in amber); their corrections are in the bar
// above. A rich editor because a plugin of it can take Enter (sending)
// and leave Shift+Enter to it; the code editor keeps every key.

import type { InputRef } from "nsh";
import { effect, signal, View } from "nsh";
import {
  baseKeymap,
  createRichEditor,
  history,
  insertContent,
  keymap,
  redo,
  RichEditor,
  RichEditorPlugin,
  type RichNodeJSON,
  setTextSelection,
  undo,
} from "nsh/base";
import type { Mark } from "./bridge";

/** What the composer does to its box; offsets in UTF-16 units. */
export interface Box {
  focus(): void;
  /** Selects from `start` to `end` (the caret, where they are one). */
  select(start: number, end: number): void;
  /** Puts `text` in place of what is selected. */
  insert(text: string): void;
  /** Gives the box this text whole, the caret at its end. */
  setText(text: string): void;
}

export function inputBox(ref: InputRef): Box {
  return {
    focus: () => ref.focus(),
    select: (start, end) => ref.setSelection(start, end),
    insert: (text) => ref.insertText(text),
    setText: (text) => {
      ref.setSelection(0, Number.MAX_SAFE_INTEGER);
      ref.insertText(text);
    },
  };
}

/** The text of a document of paragraphs: one line each. */
function plain(doc: RichNodeJSON): string {
  return (doc.content ?? [])
    .map((paragraph) => (paragraph.content ?? []).map((node) => node.text ?? "").join(""))
    .join("\n");
}

/** The lengths of the lines of `text`. */
const lines = (text: string) => text.split("\n").map((line) => line.length);

/** Where `offset` in the text is in the document: each line is a
 * paragraph, whose text starts one position in, and two positions (its
 * end and the next one's start) stand for the line break. */
export function positionOf(text: string, offset: number): number {
  let position = 1;
  let left = Math.max(0, offset);
  for (const length of lines(text)) {
    if (left <= length) return position + left;
    left -= length + 1;
    position += length + 2;
  }
  return position - 2;
}

/** The other way: the offset in the text of a position in the document. */
export function offsetOf(text: string, position: number): number {
  let start = 1;
  let offset = 0;
  for (const length of lines(text)) {
    if (position <= start + length) return offset + Math.max(0, position - start);
    offset += length + 1;
    start += length + 2;
  }
  return text.length;
}

/** The desktop's message box: Enter sends, Shift+Enter is a new line. */
export function EditorBox(props: {
  marks: () => Mark[];
  placeholder: string;
  onBox: (box: Box) => void;
  onChange: (value: string) => void;
  onSelection: (at: { start: number; end: number }) => void;
  onSubmit: () => void;
  class?: string;
}) {
  const sending = new RichEditorPlugin("send").captureKeys(["Enter"], () => props.onSubmit());
  sending.capturing = true;
  // What the engine found is drawn by this plugin's decorations.
  const checked = new RichEditorPlugin("checked");
  const session = createRichEditor({
    schema: {
      nodes: {
        doc: { content: "block+" },
        paragraph: { content: "inline*", group: "block" },
        text: { group: "inline" },
      },
    },
    plugins: [
      sending,
      history(),
      keymap({ "Shift-Enter": { command: "splitBlock" }, "Mod-z": undo(), "Shift-Mod-z": redo(), "Mod-y": redo() }),
      baseKeymap(),
      checked,
    ],
  });
  let text = "";
  // As tall as its lines, up to six.
  const height = signal(22);
  const select = (start: number, end: number) => session.run(setTextSelection(positionOf(text, start), positionOf(text, end)));
  props.onBox({
    focus: () => session.focus(),
    select,
    insert: (value) => {
      session.run(insertContent(value, "text"));
    },
    setText: (value) => {
      session.setContent(value, "text");
      text = plain(session.doc);
      select(text.length, text.length);
      props.onChange(text);
    },
  });
  // What the engine found, underlined where it is.
  effect(() => {
    const marks = props.marks();
    session.setDecorations(
      "checked",
      marks.map((mark) => ({
        from: positionOf(text, mark.start),
        to: positionOf(text, mark.end),
        kind: "inline" as const,
        attrs: {
          class: mark.spelling
            ? "underline decoration-wavy decoration-destructive"
            : "underline decoration-wavy decoration-amber-500",
        },
      })),
    );
  });
  return (
    <View class={props.class}>
      <RichEditor
        editor={session}
        testID="composer"
        placeholder={props.placeholder}
        onChange={() => {
          const now = plain(session.doc);
          if (now === text) return;
          text = now;
          props.onChange(now);
        }}
        onSelectionChange={({ selection }) => {
          const [a, b] = [offsetOf(text, selection.anchor), offsetOf(text, selection.head)];
          props.onSelection({ start: Math.min(a, b), end: Math.max(a, b) });
        }}
        onContentSizeChange={({ contentSize }) => height.set(Math.min(132, Math.max(22, contentSize.height)))}
        classes={{ content: "text-[16px] leading-[22px] text-foreground", placeholder: "text-muted-foreground" }}
        style={{ height: height() }}
      />
    </View>
  );
}
