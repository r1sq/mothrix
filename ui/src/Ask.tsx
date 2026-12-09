// SPDX-License-Identifier: MPL-2.0
//
// A question answered with text (a name, an address, a key). On the
// iPhone the system's alert with a text field; the desktop's alert (GTK,
// Win32) has none, so there it is a dialog drawn here, which `<Asking />`
// (in both shells, once) shows. A password or a key to hide while typed
// is asked in that dialog everywhere: the alert's field cannot hide it.

import { signal, Text, View } from "nsh";
import { AlertDialog, Dialog, Input } from "nsh/base";
import { onDesktop } from "./bridge";

export interface Question {
  title: string;
  description?: string;
  placeholder: string;
  /** What the field starts with. */
  value?: string;
  /** The button that answers (default "OK"). */
  ok?: string;
  /** No answer without text. */
  required?: boolean;
  /** What is typed is hidden (a password). */
  secret?: boolean;
}

/** The question the desktop shows, and who waits for its answer. */
const asked = signal<{ question: Question; answer: (text: string | null) => void } | null>(null);

/** The text typed, trimmed; null when the question was cancelled. */
export async function ask(question: Question): Promise<string | null> {
  if (!onDesktop() && !question.secret) {
    const answer = await AlertDialog.show({
      title: question.title,
      description: question.description,
      input: { placeholder: question.placeholder, defaultValue: question.value ?? "", required: question.required },
      actions: [
        { id: "cancel", label: "Cancel", role: "cancel" },
        { id: "ok", label: question.ok ?? "OK", role: "default" },
      ],
    });
    return answer.action === "ok" ? (answer.value ?? "").trim() : null;
  }
  // One at a time: one still open is cancelled.
  asked()?.answer(null);
  return new Promise((resolve) => asked.set({ question, answer: resolve }));
}

/** The desktop's dialog for [`ask`]. */
export function Asking() {
  return () => {
    const open = asked();
    if (!open) return null;
    const { question } = open;
    let typed = question.value ?? "";
    const done = (text: string | null) => {
      asked.set(null);
      open.answer(text === null ? null : text.trim());
    };
    const answer = () => {
      if (question.required && !typed.trim()) return;
      done(typed);
    };
    return (
      <Dialog
        open
        animation="fade"
        role="dialog"
        accessibilityLabel={question.title}
        onOpenChange={({ open: still }) => {
          if (!still) done(null);
        }}
        backdropClass="bg-black/50"
        class="m-auto w-[420px] rounded-2xl border border-border bg-card p-5 gap-3"
      >
        <Text class="text-[17px] font-semibold text-foreground">{question.title}</Text>
        {question.description ? <Text class="text-[14px] text-muted-foreground">{question.description}</Text> : null}
        <Input
          testID="asked"
          autoFocus
          defaultValue={question.value ?? ""}
          placeholder={question.placeholder}
          masked={question.secret}
          submitBehavior="submit"
          onChange={({ value }: { value: string }) => (typed = value)}
          onSubmit={answer}
          class="h-10 rounded-lg border border-border bg-background px-3 text-[15px] text-foreground"
        />
        <View class="flex-row justify-end gap-2 pt-1">
          <View role="button" onPress={() => done(null)} class="rounded-lg px-4 py-2 hover:bg-accent">
            <Text class="text-[15px] text-foreground">Cancel</Text>
          </View>
          <View role="button" onPress={answer} class="rounded-lg bg-primary px-4 py-2">
            <Text class="text-[15px] font-semibold text-primary-foreground">{question.ok ?? "OK"}</Text>
          </View>
        </View>
      </Dialog>
    );
  };
}
