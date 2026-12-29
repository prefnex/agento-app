import { expect, test } from "vitest";
import { readServerAddress } from "@/connect/server_address";

test("the server address is cut to its origin", () => {
  expect(readServerAddress(" https://agento.example.com/chats ")).toBe(
    "https://agento.example.com"
  );
  expect(readServerAddress("http://localhost:3333/")).toBe(
    "http://localhost:3333"
  );
});

test("a missing address, or one without TLS, stops the build", () => {
  expect(() => readServerAddress(undefined)).toThrow("Set VITE_SERVER_URL");
  expect(() => readServerAddress("agento.example.com")).toThrow(
    "Set VITE_SERVER_URL"
  );
  expect(() => readServerAddress("http://agento.example.com")).toThrow("https");
  expect(() => readServerAddress("http://localhost.example.com")).toThrow(
    "https"
  );
});
