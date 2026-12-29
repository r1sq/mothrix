// SPDX-License-Identifier: MPL-2.0
//
// The message box's views: they draw a `Composer` (composer.ts, which
// holds what the box is) and hand it what the user does. Above the field
// who an @-word may be for, the reply or edit, what is marked with its
// corrections, a voice message being recorded; then +, the format sheet,
// the field and send. The field is an `Input` on the iPhone, whose own
// spell checking marks words, and a `RichEditor` of plain paragraphs on
// the desktop (`EditorBox`), which underlines in the text what the
// engine found (misspelled words in red, LanguageTool's findings in
// amber). A rich editor because a plugin of it can take Enter (sending)
// and leave Shift+Enter to it; the code editor keeps every key.

import type { InputRef } from "nsh";
import { cleanup, effect, lifecycle, Scroll, signal, Text, untracked, View } from "nsh";
import {
  AlertDialog,
  baseKeymap,
  createRichEditor,
  history,
  Input,
  insertContent,
  keymap,
  redo,
  RichEditor,
  RichEditorPlugin,
  type RichNodeJSON,
  setTextSelection,
  undo,
} from "nsh/base";
import {
  act,
  apply,
  checked,
  draft,
  formats,
  formatted,
  mentions,
  voiceStopped,
  onDesktop,
  picked,
  pickToSend,
  place,
  settings,
  unsent,
  type Mark,
} from "./bridge";
import { boxAt, Composer, type Widget } from "./composer";
import { hint } from "./hint";
import { platform } from "./platform";
import type { Subpage } from "./Conversation";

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
  onBox: (box: Widget) => void;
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

/** The iPhone's field: an `Input` the box fills by its value. */
function PhoneField(props: { model: Composer; onSubmit: () => void; class: string }) {
  const model = props.model;
  // A text the field is given whole (a format's result); it keeps its own
  // text otherwise. It takes a value only when it differs from the one
  // given before, so the same text again goes through what it holds now
  // (typed since).
  const given = signal<string | undefined>(undefined);
  const height = signal(36);
  const field = (ref: InputRef): Widget => ({
    focus: () => ref.focus(),
    select: (start, end) => ref.setSelection(start, end),
    insert: (text) => ref.insertText(text),
    setText: (value) => {
      if (untracked(given) === value) {
        given.set(untracked(model.text) + untracked(model.composing));
        setTimeout(() => given.set(value), 0);
      } else {
        given.set(value);
      }
    },
  });
  return (
    <Input
      ref={(ref: InputRef) => model.attach(field(ref))}
      testID="composer"
      value={given()}
      multiline
      placeholder="Message"
      // On the iPhone return is a new line, the button sends.
      submitBehavior="newline"
      onSubmit={props.onSubmit}
      onChange={({ value }: { value: string }) => model.typed(value)}
      // The iPhone's keyboard corrects as the system is set (no row of
      // ours there); the desktop as the spell check setting says.
      autoCorrect={!onDesktop() || settings()?.prefs.spellcheck !== false}
      onSelectionChange={(at: { start: number; end: number }) => model.selected(at)}
      onCompositionChange={({ composing: now, text: held }: { composing: boolean; text: string }) =>
        model.composed(now ? held : "")
      }
      onContentSizeChange={({ size }: { size: { height: number } }) =>
        height.set(Math.min(120, Math.max(36, size.height + 16)))
      }
      class={props.class}
      style={{ height: height() }}
    />
  );
}

/** Recording a voice message: how long so far (the platform records).
 * The box going away meanwhile (back, another room opened) throws it
 * away: the platform would record on, unseen. Ended by something else (a
 * call, the app left), it says so, and what there is can still be sent. */
function VoiceBar(props: { onDone: () => void }) {
  const started = Date.now();
  const seconds = signal(0);
  const timer = setInterval(() => seconds.set(Math.floor((Date.now() - started) / 1000)), 250);
  const before = untracked(voiceStopped);
  const stopped = signal(false);
  effect(() => {
    const now = voiceStopped();
    if (!now || now === before) return;
    clearInterval(timer);
    untracked(() => {
      seconds.set(Math.floor(now.seconds));
      stopped.set(true);
    });
  });
  let ended = false;
  const end = (send: boolean) => {
    if (ended) return;
    ended = true;
    clearInterval(timer);
    platform().voiceEnd?.(send);
    props.onDone();
  };
  cleanup(() => {
    clearInterval(timer);
    if (!ended) {
      ended = true;
      platform().voiceEnd?.(false);
    }
  });
  return (
    <View class="flex-row items-center gap-3 px-4 py-3">
      {() => <View class={`w-3 h-3 rounded-full ${stopped() ? "bg-muted-foreground" : "bg-destructive"}`} />}
      <Text class="flex-1 text-[16px] text-foreground">
        {() => `${Math.floor(seconds() / 60)}:${String(seconds() % 60).padStart(2, "0")}${stopped() ? " · interrupted" : ""}`}
      </Text>
      <View role="button" onPress={() => end(false)} class="px-3 py-2">
        <Text class="text-[16px] text-muted-foreground">Cancel</Text>
      </View>
      <View role="button" onPress={() => end(true)} class="px-4 py-2 rounded-full bg-primary">
        <Text class="text-[16px] font-semibold text-primary-foreground">Send</Text>
      </View>
    </View>
  );
}

/** The format sheet: what is chosen goes to Rust with the box's text. */
export async function chooseFormat(model: Composer): Promise<void> {
  const answer = await AlertDialog.show({
    title: "Format",
    description: "What is selected, or the word or line at the cursor.",
    presentation: "actionSheet",
    actions: [
      ...formats().map((entry) => ({ id: entry.format, label: `${entry.label}   ${entry.example}` })),
      { id: "cancel", label: "Cancel", role: "cancel" as const },
    ],
  });
  if (answer.action && answer.action !== "cancel") model.askFormat(answer.action);
}

/** The format sheet or the emoji page for the box of the conversation
 * shown (the desktop's shortcuts). */
export function askBox(what: "format" | "emoji"): void {
  const box = boxAt(place());
  if (!box) return;
  if (what === "format") void chooseFormat(box);
  else box.askEmoji();
}

/** The message box of a conversation, drawing `model`; `sent`: a message
 * went (the conversation goes to its newest one). */
export function MessageBox(props: { model: Composer; onPage: (page: Subpage) => void; sent: () => void }) {
  const model = props.model;
  // Rust's answers, each taken only by the box that asked (by its number).
  effect(() => {
    const answer = formatted();
    if (answer) untracked(() => model.takeFormatted(answer));
  });
  effect(() => {
    const answer = checked();
    if (answer) untracked(() => model.takeChecked(answer));
  });
  effect(() => {
    const answer = mentions();
    if (answer) untracked(() => model.takeMentions(answer));
  });
  effect(() => {
    const answer = picked();
    if (answer) untracked(() => model.takeEmoji(answer));
  });
  // The draft Rust told with the conversation, and messages it gave back.
  effect(() => {
    const said = draft();
    untracked(() => model.draftTold(said));
  });
  effect(() => {
    const all = unsent();
    untracked(() => {
      if (model.takeBack(all) !== all) apply({ type: "taken_back", room: model.room, thread: model.thread });
    });
  });
  effect(() => {
    if (lifecycle() !== "active") untracked(() => model.leave());
  });
  // Gone (another conversation is shown): what is answered after that
  // has no box to show it.
  let gone = false;
  cleanup(() => {
    gone = true;
    model.dispose();
  });
  const recording = signal(false);
  const send = () => {
    if (model.send()) props.sent();
  };
  const attach = async () => {
    // The sheet takes its time: what is picked after it is for the
    // conversation of this box, whatever is shown by then.
    const where = model.place;
    const answer = await AlertDialog.show({
      presentation: "actionSheet",
      // A camera and voice messages where the platform has them (not
      // the desktop, yet).
      actions: [
        { id: "photo", label: "Photo or video" },
        ...(platform().camera ? [{ id: "camera", label: "Take a photo" }] : []),
        ...(platform().voiceStart ? [{ id: "voice", label: "Voice message" }] : []),
        { id: "file", label: "File" },
        { id: "poll", label: "Poll" },
        { id: "emoji", label: "Emoji" },
        { id: "cancel", label: "Cancel", role: "cancel" as const },
      ],
    });
    if (answer.action === "photo") pickToSend("photo", where);
    if (answer.action === "camera") platform().camera?.(where);
    if (answer.action === "file") pickToSend("file", where);
    if (answer.action === "poll") props.onPage({ name: "poll" });
    if (answer.action === "emoji") model.askEmoji();
    if (answer.action === "voice") {
      // The platform answers once the microphone records (or says why not).
      const started = (await platform().voiceStart?.()) ?? false;
      // Asking for the microphone takes its time too: a box that went
      // meanwhile shows no recording, so nobody could end it.
      if (started && gone) platform().voiceEnd?.(false);
      else if (started) recording.set(true);
    }
  };
  return (
    <View class="border-t border-border bg-background pb-[env(safe-area-inset-bottom)]">
      {() =>
        model.suggestions().length ? (
          <View class="px-3 pt-2 gap-1">
            {model.suggestions().map((member) => (
              <View
                role="button"
                onPress={() => model.mention(member)}
                class="flex-row items-center gap-2 px-2 py-1.5 rounded-lg active:bg-accent"
              >
                <Text class="text-[15px] font-semibold text-foreground">{member.name}</Text>
                <Text class="flex-1 text-[13px] text-muted-foreground line-clamp-1">{member.user_id}</Text>
              </View>
            ))}
          </View>
        ) : null
      }
      {() => {
        const mode = model.mode();
        if (!mode) return null;
        const editing = "edit" in mode;
        const message = editing ? mode.edit : mode.reply;
        return (
          <View class="flex-row items-center gap-2 px-4 pt-2">
            <View class="flex-1 border-l-2 border-primary pl-2">
              <Text class="text-[12px] font-semibold text-primary">
                {editing ? "Edit message" : `Reply to ${message.sender_name}`}
              </Text>
              <Text class="line-clamp-1 text-[13px] text-muted-foreground">{message.body}</Text>
            </View>
            <View role="button" onPress={() => model.cancelMode()} class="p-2">
              <Text class="text-muted-foreground">✕</Text>
            </View>
          </View>
        );
      }}
      {() =>
        model.marks().length ? (
          <Scroll horizontal class="max-h-[44px]" contentClass="flex-row items-center gap-2 px-3 pt-2">
            {model
              .offered()
              .slice(0, 6)
              .map((mark) => (
                <View class="flex-row items-center gap-1 rounded-full border border-border bg-card pl-3 pr-1 py-0.5">
                  <Text
                    class={`text-[14px] line-through ${mark.spelling ? "text-destructive" : "text-muted-foreground"}`}
                    tooltip={mark.message ? hint(mark.message) : undefined}
                  >
                    {mark.word}
                  </Text>
                  {mark.suggestions.slice(0, 3).map((word) => (
                    <View
                      role="button"
                      onPress={() => model.correct(mark, word)}
                      class="rounded-full px-2 py-1 active:bg-accent hover:bg-accent"
                    >
                      <Text class="text-[14px] font-semibold text-primary">{word}</Text>
                    </View>
                  ))}
                  {mark.spelling ? (
                    <View
                      role="button"
                      accessibilityLabel={`Ignore ${mark.word}`}
                      onPress={() => act("ignore_word", { word: mark.word })}
                      class="rounded-full px-2 py-1 active:bg-accent hover:bg-accent"
                    >
                      <Text class="text-[13px] text-muted-foreground">Ignore</Text>
                    </View>
                  ) : mark.message ? (
                    <Text class="max-w-[260px] px-1 text-[12px] text-muted-foreground line-clamp-1">{mark.message}</Text>
                  ) : null}
                </View>
              ))}
          </Scroll>
        ) : null
      }
      {() => (recording() ? <VoiceBar onDone={() => recording.set(false)} /> : null)}
      <View class="flex-row items-end gap-2 px-3 py-2">
        <View role="button" onPress={attach} class="w-9 h-9 rounded-full items-center justify-center bg-muted">
          <Text class="text-[22px] leading-[24px] text-foreground">+</Text>
        </View>
        <View
          role="button"
          accessibilityLabel="Format"
          onPress={() => void chooseFormat(model)}
          class="w-9 h-9 rounded-full items-center justify-center bg-muted"
        >
          <Text class="text-[15px] font-semibold text-foreground">Aa</Text>
        </View>
        {onDesktop() ? (
          <EditorBox
            marks={model.marks}
            placeholder="Message"
            onBox={(widget) => model.attach(widget)}
            onChange={(value) => model.typed(value)}
            onSelection={(at) => model.selected(at)}
            onSubmit={send}
            class="flex-1 rounded-[18px] border border-border bg-card px-2.5 py-1.5"
          />
        ) : (
          <PhoneField
            model={model}
            onSubmit={send}
            class="flex-1 rounded-[18px] border border-border bg-card px-3.5 py-2 text-[16px] text-foreground"
          />
        )}
        <View
          role="button"
          onPress={send}
          class={`w-9 h-9 rounded-full items-center justify-center ${model.sendable() ? "bg-primary" : "bg-muted"}`}
        >
          <Text class={`text-[18px] font-bold ${model.sendable() ? "text-primary-foreground" : "text-muted-foreground"}`}>
            {model.mode() && "edit" in model.mode()! ? "✓" : "↑"}
          </Text>
        </View>
      </View>
    </View>
  );
}
