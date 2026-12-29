// SPDX-License-Identifier: MPL-2.0
//
// A test's entry (ui/new-poll.test.tsx): the page a new poll is written on, alone,
// over the bridge as the app starts it. That it is done with is written
// under it, for the test to see.

import { mount, signal, Text, View } from "nsh";
import { createNavStack, NavStack } from "nsh/base";
import { start } from "../src/bridge";
import { PollPage } from "../src/Pages";

function NewPoll() {
  const nav = createNavStack<{ name: "poll" }>([{ name: "poll" }]);
  const done = signal("");
  start();
  return (
    <View class="flex-1">
      <NavStack state={nav} class="flex-1">
        {() => <PollPage onDone={() => done.set("done")} />}
      </NavStack>
      <Text>{() => (done() ? `the page is ${done()}` : "")}</Text>
    </View>
  );
}

mount(NewPoll);
