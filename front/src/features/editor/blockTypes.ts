import {
  Type,
  Heading1,
  Heading2,
  Heading3,
  List,
  ListOrdered,
  ChevronRight,
  Code,
  Quote,
  Minus,
  AlertCircle,
  type LucideIcon,
} from "lucide-react";

export interface BlockTypeDefinition {
  type: string;
  label: string;
  description: string;
  icon: LucideIcon;
  keywords: string[];
  group: string;
  properties?: Record<string, unknown>;
}

export const BLOCK_TYPES: BlockTypeDefinition[] = [
  {
    type: "text",
    label: "Text",
    description: "Plain text block",
    icon: Type,
    keywords: ["text", "paragraph", "plain"],
    group: "Basic",
  },
  {
    type: "heading",
    label: "Heading 1",
    description: "Large heading",
    icon: Heading1,
    keywords: ["heading", "h1", "title"],
    group: "Basic",
    properties: { level: 1 },
  },
  {
    type: "heading",
    label: "Heading 2",
    description: "Medium heading",
    icon: Heading2,
    keywords: ["heading", "h2", "subtitle"],
    group: "Basic",
    properties: { level: 2 },
  },
  {
    type: "heading",
    label: "Heading 3",
    description: "Small heading",
    icon: Heading3,
    keywords: ["heading", "h3"],
    group: "Basic",
    properties: { level: 3 },
  },
  {
    type: "bullet-list",
    label: "Bulleted List",
    description: "Simple bulleted list",
    icon: List,
    keywords: ["bullet", "list", "unordered"],
    group: "Lists",
  },
  {
    type: "numbered-list",
    label: "Numbered List",
    description: "Numbered list",
    icon: ListOrdered,
    keywords: ["numbered", "list", "ordered"],
    group: "Lists",
  },
  {
    type: "toggle-list",
    label: "Toggle List",
    description: "Collapsible content",
    icon: ChevronRight,
    keywords: ["toggle", "collapse", "expand"],
    group: "Lists",
  },
  {
    type: "code",
    label: "Code",
    description: "Code block",
    icon: Code,
    keywords: ["code", "snippet", "programming"],
    group: "Media",
  },
  {
    type: "quote",
    label: "Quote",
    description: "Block quote",
    icon: Quote,
    keywords: ["quote", "blockquote", "citation"],
    group: "Media",
  },
  {
    type: "divider",
    label: "Divider",
    description: "Horizontal divider",
    icon: Minus,
    keywords: ["divider", "separator", "line", "hr"],
    group: "Media",
  },
  {
    type: "callout",
    label: "Callout",
    description: "Highlighted callout box",
    icon: AlertCircle,
    keywords: ["callout", "info", "warning", "note"],
    group: "Media",
  },
];

export function filterBlockTypes(query: string): BlockTypeDefinition[] {
  if (!query) return BLOCK_TYPES;
  const lower = query.toLowerCase();
  return BLOCK_TYPES.filter(
    (bt) =>
      bt.label.toLowerCase().includes(lower) ||
      bt.keywords.some((kw) => kw.includes(lower))
  );
}

export function groupBlockTypes(
  items: BlockTypeDefinition[]
): Map<string, BlockTypeDefinition[]> {
  const groups = new Map<string, BlockTypeDefinition[]>();
  for (const item of items) {
    const group = groups.get(item.group) ?? [];
    group.push(item);
    groups.set(item.group, group);
  }
  return groups;
}
