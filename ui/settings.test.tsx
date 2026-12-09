// SPDX-License-Identifier: MPL-2.0
//
// The settings page draws the rows Rust sends: the preferences in Rust's
// words, a choice sent back as the row's key and the choice's value, and
// the own sections with what each may do (a subsection listed with its
// parent in the unread view, moves only among its siblings). Rust's
// answers are played by this test (the samples mothrix-ffi writes,
// changed a little).

import { expect, open, test } from "nsh/test";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";

const section = (name: string, unread: string, up: boolean, down: boolean) => ({
  name,
  label: name.split("/").pop(),
  depth: name.includes("/") ? 1 : 0,
  unread,
  up,
  down,
  rooms: 1,
});

/** The settings page, with the sections given told. */
async function inSettings(sections: ReturnType<typeof section>[] = []) {
  const told = JSON.parse(JSON.stringify(snapshot));
  told.snapshot.open_room = null;
  told.snapshot.settings.section_rows = sections;
  told.snapshot.settings.sections = sections.map((row) => row.name);
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  await app.waitFor("text:Settings");
  await app.press("text:Settings");
  await app.waitFor("text:Read receipts");
  return app;
}

function sent(app: Awaited<ReturnType<typeof open>>) {
  return app.host
    .posts()
    .filter((post) => post.name === "act")
    .map((post) => JSON.parse(String(post.data)));
}

/** What the next dialog offers; it is cancelled. */
function offers(app: Awaited<ReturnType<typeof open>>): Promise<string[]> {
  return new Promise((done) =>
    app.onDialog((dialog) => {
      done(dialog.buttons);
      return "Cancel";
    }),
  );
}

test("every row Rust sends is listed, in its words", async () => {
  const app = await inSettings();
  for (const row of snapshot.snapshot.settings.rows) {
    await app.waitFor(`text:${row.label}`);
  }
  // A note is said with its row.
  await app.waitFor("text:Your server fetches the pages, so it learns the links (also from encrypted rooms).");
});

test("a choice goes to Rust as the row's key and the choice's value", async () => {
  const app = await inSettings();
  app.onDialog((dialog) => (dialog.buttons.includes("how many") ? "how many" : null));
  await app.press("text:Read receipts");
  await app.waitUntil(() => sent(app).some((action) => action.type === "set_pref"));
  const set = sent(app).find((action) => action.type === "set_pref");
  expect([set.name, set.value]).toEqual(["read_receipts", "count"]);
});

test("a subsection in the unread view with its parent is marked and offers no unread change of its own", async () => {
  const app = await inSettings([
    section("Work", "picked", false, true),
    section("Work/Clients", "inherited", false, false),
    section("Family", "no", true, false),
  ]);
  await app.waitFor("text:└ Clients");
  // The mark: Work's own, and Clients' with it; none for Family.
  expect(app.count("text:●")).toBe(2);
  const asked = offers(app);
  await app.press("text:└ Clients");
  const clients = await asked;
  expect(clients.filter((label) => label.includes("unread view"))).toEqual([]);
  // The only subsection moves neither way.
  expect(clients.filter((label) => label.startsWith("Move"))).toEqual([]);
  expect(clients).toContain("Rename…");
});

test("what a section offers follows its row", async () => {
  const app = await inSettings([
    section("Work", "picked", false, true),
    section("Work/Clients", "inherited", false, false),
    section("Family", "no", true, false),
  ]);
  await app.waitFor("text:Family");
  let asked = offers(app);
  await app.press("text:Family");
  const family = await asked;
  expect(family).toContain("Also in the unread view");
  expect(family).toContain("Move up");
  expect(family).not.toContain("Move down");

  asked = offers(app);
  await app.press("text:Work");
  const work = await asked;
  expect(work).toContain("Not in the unread view");
  expect(work).toContain("Move down");
  expect(work).not.toContain("Move up");
});

test("picking a section for the unread view names it alone", async () => {
  const app = await inSettings([section("Family", "no", false, false)]);
  app.onDialog((dialog) => (dialog.buttons.includes("Also in the unread view") ? "Also in the unread view" : null));
  await app.press("text:Family");
  await app.waitUntil(() => sent(app).some((action) => action.type === "keep_section_unread"));
  const kept = sent(app).find((action) => action.type === "keep_section_unread");
  expect([kept.name, kept.keep]).toEqual(["Family", true]);
  expect(sent(app).some((action) => action.type === "set_pref")).toBe(false);
});
