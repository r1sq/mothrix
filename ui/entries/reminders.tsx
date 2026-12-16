// SPDX-License-Identifier: MPL-2.0
//
// A test's entry (ui/reminders.test.tsx): the reminders page and, when
// another time is asked for one, the page of the times, over the bridge
// as the app starts it. What the pages ask of the pages around them
// ("opened", "done") is written under them, for the test to see.

import { mount, signal, Text, View } from "nsh";
import { createNavStack, NavStack } from "nsh/base";
import { start } from "../src/bridge";
import { askWhen, RemindPage, RemindersPage } from "../src/Reminders";

type Route = { name: "reminders" } | { name: "remind"; event_id: string; room?: string };

function Reminders() {
  const nav = createNavStack<Route>([{ name: "reminders" }]);
  const asked = signal("");
  start();
  return (
    <View class="flex-1">
      <NavStack state={nav} class="flex-1">
        {(route) =>
          route.name === "remind" ? (
            <RemindPage
              event_id={route.event_id}
              room={route.room}
              onDone={() => {
                asked.set("done");
                nav.remove(route);
              }}
            />
          ) : (
            <RemindersPage
              onOpened={() => asked.set("opened")}
              onAgain={(reminder) => {
                const of = { event_id: reminder.event_id, room: reminder.room };
                void askWhen(of, () => nav.push({ name: "remind", ...of }));
              }}
            />
          )
        }
      </NavStack>
      <Text>{() => (asked() ? `the page asked: ${asked()}` : "")}</Text>
    </View>
  );
}

mount(Reminders);
