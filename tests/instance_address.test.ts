import { expect, test } from "vitest";
import { readAddress } from "@/connect/instance_address";

test("an address is completed and cut to its origin", () => {
  expect(readAddress(" agento.example.com/chats ")).toBe(
    "https://agento.example.com"
  );
  expect(readAddress("http://localhost:3333/")).toBe("http://localhost:3333");
});

test("only this device may be reached without TLS", () => {
  expect(() => readAddress("http://agento.example.com")).toThrow("insecure");
  expect(() => readAddress("http://localhost.example.com")).toThrow("insecure");
  expect(() => readAddress("ftp://agento.example.com")).toThrow("invalid");
  expect(() => readAddress("not an address")).toThrow("invalid");
});
