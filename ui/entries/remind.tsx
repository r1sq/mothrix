// SPDX-License-Identifier: MPL-2.0
//
// A test's entry (ui/reminders.test.tsx): the page that asks when to be
// reminded of a message of the conversation shown, alone, over the
// bridge as the app starts it. That it is done is written under it.

import { mount, signal, Text, View } from "nsh";
import { createNavStack, NavStack } from "nsh/base";
import { start, started } from "../src/bridge";
import { RemindPage } from "../src/Reminders";

function Remind() {
  const nav = createNavStack<{ name: "remind" }>([{ name: "remind" }]);
  const done = signal(false);
  start();
  return (
    <View class="flex-1">
      {/* Once Rust said what is open: the page is made over that conversation. */}
      {() =>
        started() ? (
          <NavStack state={nav} class="flex-1">
            {() => <RemindPage event_id="$1" onDone={() => done.set(true)} />}
          </NavStack>
        ) : null
      }
      <Text>{() => (done() ? "the page asked: done" : "")}</Text>
    </View>
  );
}

mount(Remind);
