// SPDX-License-Identifier: MPL-2.0
//
// A test's entry (ui/reminders.test.tsx): what a message's "Remind me…"
// does (`askWhen`) for a message of the conversation shown, over the
// bridge as the app starts it. That the page of the times was asked for
// is written under the button.

import { mount, signal, Text, View } from "nsh";
import { start, started } from "../src/bridge";
import { askWhen } from "../src/Reminders";

function AskWhen() {
  const page = signal(false);
  start();
  return (
    <View class="flex-1">
      {() =>
        started() ? (
          <View testID="ask" role="button" onPress={() => void askWhen({ event_id: "$1" }, () => page.set(true))}>
            <Text>Remind me…</Text>
          </View>
        ) : null
      }
      <Text>{() => (page() ? "asked for the page" : "")}</Text>
    </View>
  );
}

mount(AskWhen);
