// SPDX-License-Identifier: MPL-2.0
//
// A test's entry (ui/open-polls.test.tsx): the open polls page alone,
// over the bridge as the app starts it. What the page asks of the pages
// around it ("opened") is written under it, for the test to see.

import { mount, signal, Text, View } from "nsh";
import { createNavStack, NavStack } from "nsh/base";
import { start } from "../src/bridge";
import { OpenPollsPage } from "../src/OpenPolls";

function Polls() {
  const nav = createNavStack<{ name: "polls" }>([{ name: "polls" }]);
  const asked = signal("");
  start();
  return (
    <View class="flex-1">
      <NavStack state={nav} class="flex-1">
        {() => <OpenPollsPage onOpened={() => asked.set("opened")} />}
      </NavStack>
      <Text>{() => (asked() ? `the page asked: ${asked()}` : "")}</Text>
    </View>
  );
}

mount(Polls);
