// SPDX-License-Identifier: MPL-2.0
//
// Emoji verification over everything else, as Rust tells it: a request
// to accept, the seven emoji to compare, waiting, done or failed.

import { Text, View } from "nsh";
import { act, verify } from "./bridge";

function Button(props: { label: string; primary?: boolean; danger?: boolean; onPress: () => void }) {
  return (
    <View
      role="button"
      onPress={props.onPress}
      class={`flex-1 h-12 rounded-xl items-center justify-center ${props.primary ? "bg-primary" : "bg-muted"}`}
    >
      <Text
        class={`text-[17px] font-semibold ${
          props.primary ? "text-primary-foreground" : props.danger ? "text-destructive" : "text-foreground"
        }`}
      >
        {props.label}
      </Text>
    </View>
  );
}

export function VerifySheet() {
  return () => {
    const state = verify();
    if (!state) return null;
    const answer = (answer: "accept" | "confirm" | "cancel") => act("verify_answer", { answer });
    const close = () => act("verify_close");
    let title = "";
    let text = "";
    let body = null;
    let buttons = null;
    if (typeof state === "object" && "Incoming" in state) {
      title = "Verify this device?";
      text = `${state.Incoming.device} asks to verify this device. Do it only if that is yours.`;
      buttons = [
        <Button label="Not now" danger onPress={() => answer("cancel")} />,
        <Button label="Verify" primary onPress={() => answer("accept")} />,
      ];
    } else if (typeof state === "object" && "Emojis" in state) {
      title = "Do these match?";
      text = "The other device shows emoji too. They must be the same, in the same order.";
      body = (
        <View class="flex-row flex-wrap justify-center gap-3 py-2">
          {state.Emojis.map(([emoji, name]) => (
            <View class="items-center w-[72px] gap-1">
              <Text class="text-[40px]">{emoji}</Text>
              <Text class="text-[12px] text-muted-foreground text-center">{name}</Text>
            </View>
          ))}
        </View>
      );
      buttons = [
        <Button label="They differ" danger onPress={() => answer("cancel")} />,
        <Button label="They match" primary onPress={() => answer("confirm")} />,
      ];
    } else if (typeof state === "object" && "Failed" in state) {
      title = "Not verified";
      text = state.Failed;
      buttons = [<Button label="OK" primary onPress={close} />];
    } else if (state === "Done") {
      title = "Verified";
      text = "This device and the other one trust each other now.";
      buttons = [<Button label="Done" primary onPress={close} />];
    } else {
      title = state === "Confirming" ? "Almost done" : "Waiting";
      text = state === "Confirming" ? "Waiting for the other device to confirm too." : "Waiting for the other device…";
      buttons = [<Button label="Cancel" danger onPress={() => answer("cancel")} />];
    }
    return (
      <View class="absolute inset-0 justify-end bg-black/40">
        <View class="rounded-t-3xl bg-card px-5 pt-6 pb-[calc(env(safe-area-inset-bottom)+16px)] gap-3">
          <Text class="text-[22px] font-bold text-foreground text-center">{title}</Text>
          <Text class="text-[15px] text-muted-foreground text-center">{text}</Text>
          {body}
          <View class="flex-row gap-3 pt-2">{buttons}</View>
        </View>
      </View>
    );
  };
}
