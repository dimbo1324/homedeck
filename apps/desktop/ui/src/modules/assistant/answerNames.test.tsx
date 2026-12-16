import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { AnswerView } from "./AnswerView";

describe("names behind pseudonyms", () => {
  it("adds a known name after its pseudonym and leaves the rest as written", () => {
    render(
      <AnswerView
        text={"**u1** asked, u2 answered; menu1 is a word"}
        names={{ u1: "Ana" }}
        onOpenSource={() => {}}
      />,
    );
    const answer = screen.getByTestId("assistant-answer");
    expect(answer.textContent).toBe("u1 (Ana) asked, u2 answered; menu1 is a word");
    expect(answer.querySelector("strong")?.textContent).toBe("u1 (Ana)");
  });

  it("never turns a name into markup", () => {
    render(
      <AnswerView
        text="u1 wrote"
        names={{ u1: "<img src=x onerror=alert(1)>" }}
        onOpenSource={() => {}}
      />,
    );
    const answer = screen.getByTestId("assistant-answer");
    expect(answer.querySelector("img")).toBeNull();
    expect(answer.textContent).toContain("<img");
  });
});
