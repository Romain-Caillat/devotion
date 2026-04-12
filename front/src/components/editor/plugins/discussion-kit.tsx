'use client';

import type { TComment } from '@/components/ui/comment';

import { createPlatePlugin } from 'platejs/react';

import { BlockDiscussion } from '@/components/ui/block-discussion';

export type TDiscussion = {
  id: string;
  comments: TComment[];
  createdAt: Date;
  isResolved: boolean;
  userId: string;
  documentContent?: string;
};

// The upstream shadcn registry for @platejs/yjs DiscussionKit ships with
// hardcoded mock users (alice/bob/charlie) and mock discussions as examples.
// We strip them here so no fake data leaks into the UI. Real comment
// persistence will be wired when the backend comment service is integrated
// in a follow-up story.
const discussionsData: TDiscussion[] = [];

const usersData: Record<
  string,
  { id: string; avatarUrl: string; name: string; hue?: number }
> = {};

// This plugin is purely UI. It's only used to store the discussions and users data
export const discussionPlugin = createPlatePlugin({
  key: 'discussion',
  options: {
    currentUserId: 'self',
    discussions: discussionsData,
    users: usersData,
  },
})
  .configure({
    render: { aboveNodes: BlockDiscussion },
  })
  .extendSelectors(({ getOption }) => ({
    currentUser: () => getOption('users')[getOption('currentUserId')],
    user: (id: string) => getOption('users')[id],
  }));

export const DiscussionKit = [discussionPlugin];
