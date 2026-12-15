// SPDX-License-Identifier: MPL-2.0
//
// A test's entry (ui/drafts.test.tsx): the drafts page alone, over the
// bridge as the app starts it. What the page asks of the pages around
// it ("done", "shown") is written under it, for the test to see.

import { mount, signal, Text, View } from "nsh";
import { createNavStack, NavStack } from "nsh/base";
import { start } from "../src/bridge";
import { DraftsPage } from "../src/Drafts";

function Drafts() {
  const nav = createNavStack<{ name: "drafts" }>([{ name: "drafts" }]);
  const asked = signal("");
  start();
  return (
    <View class="flex-1">
      <NavStack state={nav} class="flex-1">
        {() => <DraftsPage onDone={() => asked.set("done")} onShown={() => asked.set("shown")} />}
      </NavStack>
      <Text>{() => (asked() ? `the page asked: ${asked()}` : "")}</Text>
    </View>
  );
}

mount(Drafts);
