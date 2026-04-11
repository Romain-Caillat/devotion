import { useEffect, useRef, useCallback, useState } from "react";
import {
  filterBlockTypes,
  groupBlockTypes,
  type BlockTypeDefinition,
} from "./blockTypes";

export interface SlashMenuPosition {
  top: number;
  left: number;
}

interface SlashCommandMenuProps {
  query: string;
  position: SlashMenuPosition;
  onSelect: (blockType: BlockTypeDefinition) => void;
  onClose: () => void;
}

export function SlashCommandMenu({
  query,
  position,
  onSelect,
  onClose,
}: SlashCommandMenuProps) {
  const menuRef = useRef<HTMLDivElement>(null);
  const [selectedIndex, setSelectedIndex] = useState(0);

  const filtered = filterBlockTypes(query);
  const groups = groupBlockTypes(filtered);

  // Reset selection when filter changes
  useEffect(() => {
    setSelectedIndex(0);
  }, [query]);

  // Adjust position to avoid overflow
  const adjustedPosition = useAdjustedPosition(position);

  // Close on outside click
  useEffect(() => {
    function handleClick(e: MouseEvent) {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onClose();
      }
    }
    document.addEventListener("mousedown", handleClick);
    return () => document.removeEventListener("mousedown", handleClick);
  }, [onClose]);

  // Keyboard navigation: Arrow Up/Down, Enter, Escape
  useEffect(() => {
    function handleKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onClose();
        return;
      }
      // Only capture navigation keys when there are items to navigate
      if (filtered.length === 0) return;
      if (e.key === "ArrowDown") {
        e.preventDefault();
        e.stopPropagation();
        setSelectedIndex((prev) =>
          prev < filtered.length - 1 ? prev + 1 : 0
        );
        return;
      }
      if (e.key === "ArrowUp") {
        e.preventDefault();
        e.stopPropagation();
        setSelectedIndex((prev) =>
          prev > 0 ? prev - 1 : filtered.length - 1
        );
        return;
      }
      if (e.key === "Enter") {
        e.preventDefault();
        e.stopPropagation();
        onSelect(filtered[selectedIndex]);
        return;
      }
    }
    document.addEventListener("keydown", handleKeyDown, true);
    return () => document.removeEventListener("keydown", handleKeyDown, true);
  }, [onClose, onSelect, filtered, selectedIndex]);

  // Scroll selected item into view
  useEffect(() => {
    const el = menuRef.current?.querySelector(`[data-index="${selectedIndex}"]`);
    el?.scrollIntoView({ block: "nearest" });
  }, [selectedIndex]);

  let itemIndex = 0;

  return (
    <div
      ref={menuRef}
      className="fixed z-50 w-[280px] rounded-lg border bg-popover p-1 shadow-md"
      style={{
        top: adjustedPosition.top,
        left: adjustedPosition.left,
      }}
      aria-label="Block type menu"
    >
      <div className="max-h-[320px] overflow-y-auto">
        {filtered.length === 0 && (
          <div className="py-4 text-center text-sm text-muted-foreground">
            No matching block types
          </div>
        )}
        {Array.from(groups.entries()).map(([group, items]) => (
          <div key={group} className="p-1">
            <div className="px-2 py-1.5 text-xs font-medium text-muted-foreground">
              {group}
            </div>
            {items.map((item) => {
              const currentIndex = itemIndex++;
              const isSelected = currentIndex === selectedIndex;
              return (
                <button
                  key={`${item.type}|${item.label}`}
                  data-index={currentIndex}
                  className={`flex w-full cursor-default items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm outline-none select-none ${
                    isSelected ? "bg-muted text-foreground" : ""
                  }`}
                  onClick={() => onSelect(item)}
                  onMouseEnter={() => setSelectedIndex(currentIndex)}
                  type="button"
                >
                  <item.icon className="size-4 shrink-0 text-muted-foreground" />
                  <div className="flex flex-col">
                    <span className="text-sm">{item.label}</span>
                    <span className="text-xs text-muted-foreground">
                      {item.description}
                    </span>
                  </div>
                </button>
              );
            })}
          </div>
        ))}
      </div>
    </div>
  );
}

function useAdjustedPosition(position: SlashMenuPosition): SlashMenuPosition {
  const { top, left } = position;
  const menuHeight = 320;
  const viewportHeight =
    typeof window !== "undefined" ? window.innerHeight : 800;

  const shouldFlipAbove = top + menuHeight > viewportHeight - 16;
  const adjustedTop = shouldFlipAbove ? top - menuHeight - 8 : top;

  const maxLeft =
    typeof window !== "undefined" ? window.innerWidth - 296 : left;
  const adjustedLeft = Math.min(left, maxLeft);

  return { top: Math.max(8, adjustedTop), left: Math.max(8, adjustedLeft) };
}
