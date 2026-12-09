// SPDX-License-Identifier: MPL-2.0
//
// A test's entry (ui/find.test.tsx): "Find a room" alone, the desktop's
// Ctrl+K page (the iPhone has no way to it), over the bridge as the app
// starts it.

import { mount } from "nsh";
import { createNavStack, NavStack } from "nsh/base";
import { start } from "../src/bridge";
import { FindRoom } from "../src/Search";

function Find() {
  const nav = createNavStack<{ name: "find" }>([{ name: "find" }]);
  start();
  return <NavStack state={nav} class="flex-1">{() => <FindRoom onDone={() => {}} />}</NavStack>;
}

mount(Find);
