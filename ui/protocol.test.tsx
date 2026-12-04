// SPDX-License-Identifier: MPL-2.0
//
// The screens against what Rust really sends: the samples mothrix-ffi
// writes (`MOTHRIX_WRITE_FIXTURES=1 cargo test -p mothrix-ffi`), which the
// Swift side decodes in its tests too. The app is opened as on the
// iPhone, this test playing the Swift host: events come as `event`, the
// actions leave as `act`.

import { expect, open, test } from "nsh/test";
import events from "../ios/MothrixTests/Fixtures/events.json";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";

async function started() {
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  return app;
}

function unread(texts: string[]) {
  return texts.filter((text) => text.includes("could not read an event"));
}

test("the snapshot shows the open room's conversation", async () => {
  const app = await started();
  await app.waitFor("text:Yes!");
  expect(app.shows("text:Lunch?")).toBe(true);
  expect(unread(app.texts())).toEqual([]);
});

test("every kind of event is read", async () => {
  const app = await started();
  for (const event of events) {
    await app.host.send("event", JSON.stringify(event));
    expect(unread(app.texts())).toEqual([]);
  }
});

test("every action says where the screens were", async () => {
  const app = await started();
  await app.waitFor("text:Yes!");
  await app.type("text:Message", "hello");
  await app.press("text:↑");
  const sent = app.host
    .posts()
    .filter((post) => post.name === "act")
    .map((post) => JSON.parse(String(post.data)));
  expect(sent.find((action) => action.type === "send")?.in_room).toBe("!a");
});
