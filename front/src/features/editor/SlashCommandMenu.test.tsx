import { describe, expect, it, vi, afterEach } from "vitest";
import { render, cleanup, screen, fireEvent } from "@testing-library/react";
import axe from "axe-core";
import { SlashCommandMenu } from "./SlashCommandMenu";
import { BLOCK_TYPES, type BlockTypeDefinition } from "./blockTypes";

afterEach(cleanup);

const defaultProps = {
  query: "",
  position: { top: 100, left: 100 },
  onSelect: vi.fn(),
  onClose: vi.fn(),
};

describe("SlashCommandMenu", () => {
  it("renders all block types when query is empty", () => {
    render(<SlashCommandMenu {...defaultProps} />);
    for (const bt of BLOCK_TYPES) {
      expect(screen.getByText(bt.label)).toBeInTheDocument();
    }
  });

  it("filters items based on query", () => {
    render(<SlashCommandMenu {...defaultProps} query="head" />);
    expect(screen.getByText("Heading 1")).toBeInTheDocument();
    expect(screen.getByText("Heading 2")).toBeInTheDocument();
    expect(screen.getByText("Heading 3")).toBeInTheDocument();
    expect(screen.queryByText("Divider")).not.toBeInTheDocument();
  });

  it("shows empty message when no matches", () => {
    render(<SlashCommandMenu {...defaultProps} query="zzzzzzz" />);
    expect(screen.getByText("No matching block types")).toBeInTheDocument();
  });

  it("calls onSelect when an item is clicked", () => {
    const onSelect = vi.fn();
    render(<SlashCommandMenu {...defaultProps} onSelect={onSelect} />);
    fireEvent.click(screen.getByText("Heading 1"));
    expect(onSelect).toHaveBeenCalledTimes(1);
    const selected: BlockTypeDefinition = onSelect.mock.calls[0][0];
    expect(selected.type).toBe("heading");
    expect(selected.label).toBe("Heading 1");
    expect(selected.properties).toEqual({ level: 1 });
  });

  it("calls onClose on Escape key", () => {
    const onClose = vi.fn();
    render(<SlashCommandMenu {...defaultProps} onClose={onClose} />);
    fireEvent.keyDown(document, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("calls onClose on outside click", () => {
    const onClose = vi.fn();
    render(
      <div>
        <div data-testid="outside">Outside</div>
        <SlashCommandMenu {...defaultProps} onClose={onClose} />
      </div>
    );
    fireEvent.mouseDown(screen.getByTestId("outside"));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("navigates with ArrowDown and selects with Enter", () => {
    const onSelect = vi.fn();
    render(<SlashCommandMenu {...defaultProps} onSelect={onSelect} />);

    // First item (Text) is selected by default
    // ArrowDown → second item (Heading 1)
    fireEvent.keyDown(document, { key: "ArrowDown" });
    // ArrowDown → third item (Heading 2)
    fireEvent.keyDown(document, { key: "ArrowDown" });
    // Enter → select Heading 2
    fireEvent.keyDown(document, { key: "Enter" });

    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(onSelect.mock.calls[0][0].label).toBe("Heading 2");
  });

  it("navigates with ArrowUp and wraps around", () => {
    const onSelect = vi.fn();
    render(<SlashCommandMenu {...defaultProps} onSelect={onSelect} />);

    // ArrowUp from first item → wraps to last item
    fireEvent.keyDown(document, { key: "ArrowUp" });
    fireEvent.keyDown(document, { key: "Enter" });

    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(onSelect.mock.calls[0][0].label).toBe(
      BLOCK_TYPES[BLOCK_TYPES.length - 1].label
    );
  });

  it("has correct ARIA attributes", () => {
    render(<SlashCommandMenu {...defaultProps} />);
    const menu = screen.getByLabelText("Block type menu");
    expect(menu).toBeInTheDocument();
  });

  it("passes axe-core accessibility check", async () => {
    const { container } = render(
      <div>
        <SlashCommandMenu {...defaultProps} />
      </div>
    );
    const results = await axe.run(container);
    expect(results.violations).toEqual([]);
  });
});
