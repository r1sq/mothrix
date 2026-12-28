// SPDX-License-Identifier: MPL-2.0
//
// The words shown over something while the pointer rests on it, on the
// desktop. nsh shows no bare text as a tooltip, and its Tooltip has no
// look of its own.

import { Text, type JSX } from "nsh";
import { Tooltip } from "nsh/base";

/** What an element's `tooltip` takes for `words`. */
export function hint(words: string): JSX.Element {
  return (
    <Tooltip class="max-w-[320px] rounded-md border border-border bg-card px-2 py-1 shadow-md">
      <Text class="text-[13px] text-foreground">{words}</Text>
    </Tooltip>
  );
}
