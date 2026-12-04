import assert from "node:assert/strict";
import { parseSseBuffer } from "../src/client.ts";

const single = parseSseBuffer('event: delta\ndata: {"text":"hi"}\n\n');
assert.deepEqual(single.events, [{ type: "delta", data: { text: "hi" } }]);
assert.equal(single.rest, "");

const multi = parseSseBuffer(
  'event: delta\ndata: {"text":"a"}\n\nevent: done\ndata: {}\n\n',
);
assert.deepEqual(
  multi.events.map((event) => event.type),
  ["delta", "done"],
);

const first = parseSseBuffer('event: delta\ndata: {"text":"split"');
assert.equal(first.events.length, 0);
const second = parseSseBuffer(first.rest + '}\n\n');
assert.deepEqual(second.events, [{ type: "delta", data: { text: "split" } }]);

const multiline = parseSseBuffer("data: a\ndata: b\n\n");
assert.equal(multiline.events[0].data, "a\nb");

console.log("ts sse tests passed");
