import { afterEach, expect, test, vi } from "vitest";
import { liveStream } from "@/live/stream";

class FakeRequest {
  static last: FakeRequest;
  status = 200;
  responseText = "";
  headers: Record<string, string> = {};
  onprogress: () => void = () => undefined;
  onloadend: () => void = () => undefined;
  constructor() {
    FakeRequest.last = this;
  }
  open = vi.fn();
  send = vi.fn();
  setRequestHeader(name: string, value: string): void {
    this.headers[name] = value;
  }
  abort(): void {
    this.onloadend();
  }
  receive(text: string): void {
    this.responseText += text;
    this.onprogress();
  }
}

const frame = (type: string) =>
  `data: ${JSON.stringify({ payload: { type } })}\n\n`;

afterEach(() => {
  liveStream.close();
  vi.unstubAllGlobals();
});

test("delivers every event once, whether they arrive together or in pieces", () => {
  vi.stubGlobal("XMLHttpRequest", FakeRequest);
  vi.stubGlobal("fetch", () => Promise.resolve(new Response(null)));
  const types: string[] = [];
  const stop = liveStream.listen(({ type }) => types.push(type));

  liveStream.open("users/1/live");
  const request = FakeRequest.last;
  expect(request.headers.Accept).toBe("text/event-stream");

  request.receive(":ok\n\n");
  request.receive(frame("first") + frame("second"));
  const third = frame("third");
  request.receive(third.slice(0, 12));
  expect(types).toEqual(["first", "second"]);
  request.receive(third.slice(12));
  expect(types).toEqual(["first", "second", "third"]);
  stop();
});
