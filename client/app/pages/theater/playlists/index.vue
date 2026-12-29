<template>
  <!-- The playlists of a realm (`docs/design.md`, 「The console」): each by its name, how many episodes it holds and
       how long they run. A playlist opens its episodes, how far the viewer has come and the way to go on. -->
  <TheaterFrame id="theater-playlists" nav realms :actions="actions">
    <template #create="{ cell }">
      <CreateButton :class="cell" :label="$t('theater.action.new_playlist')" @click="making = true" />
    </template>

    <div ref="scroller" class="min-h-0 flex-1 overflow-y-auto pb-(--bmo-create-room)">
      <p v-if="playlistsFailed[realm] && !shown.length" role="alert" class="badge-ink p-4 text-sm text-error">{{ $t("theater.error.playlists_failed") }}</p>

      <ContentSkeleton v-else-if="!playlistsRead[realm]" list-class="flex flex-col py-2" :rows="4" :label="$t('theater.status.playlists_loading')">
        <div class="flex h-15 items-center gap-3 px-4">
          <SkeletonBar class="size-6 shrink-0 rounded-md" />
          <div class="flex flex-1 flex-col"><SkeletonLine size="base" width="w-1/3" /><SkeletonLine width="w-1/5" /></div>
        </div>
      </ContentSkeleton>

      <EmptyState v-else-if="!shown.length" :text="$t('theater.message.no_playlists')" class="p-4" />

      <MovingList v-else class="flex flex-col py-2" :aria-label="$t('theater.label.playlists')">
        <li v-for="playlist in shown" :key="playlist.id" class="flex min-w-0 items-center gap-2 px-2 sm:px-4">
          <UPageCard
            :to="`/theater/playlists/${playlist.id}`"
            variant="ghost"
            icon="i-material-symbols-playlist-play"
            :title="playlist.name"
            :description="$t('theater.label.episodes_count', { n: countText(playlist.episodeIds.length) })"
            class="min-w-0 flex-1"
            :ui="ROW_UI"
          >
            <span class="shrink-0 text-sm text-muted tabular-nums">{{ lengthClock(playlist.durationMs) }}</span>
          </UPageCard>

          <UDropdownMenu :modal="false" :ui="{ item: 'pointer-coarse:min-h-11' }" :items="menuOf(playlist)" :content="{ align: 'end' }">
            <IconButton icon="i-material-symbols-more-vert" class="pointer-coarse:size-11 pointer-coarse:justify-center" :label="$t('common.action.more')" />
          </UDropdownMenu>
        </li>
      </MovingList>
    </div>

    <NameDialog v-model:open="making" :title="$t('theater.heading.new_playlist')" :action="$t('theater.action.make')" :send="make" />
    <NameDialog v-model:open="renaming" :title="$t('theater.heading.rename_playlist')" :action="$t('common.action.save')" :current="chosen?.name ?? ''" :send="rename" />
    <ShareDialog v-if="chosen" v-model:open="sharing" :road="road" :spans="spans" :span="FIRST_SPAN" :subject="chosen.name" />
  </TheaterFrame>
</template>

<script setup lang="ts">
import { computed, ref, useTemplateRef, watch } from "vue";
import { navigateTo } from "nuxt/app";
import { useI18n } from "vue-i18n";
import ContentSkeleton from "bmo-ui/app/components/ContentSkeleton.vue";
import CreateButton from "bmo-ui/app/components/CreateButton.vue";
import EmptyState from "bmo-ui/app/components/EmptyState.vue";
import IconButton from "bmo-ui/app/components/IconButton.vue";
import MovingList from "bmo-ui/app/components/MovingList.vue";
import ShareDialog from "bmo-ui/app/components/ShareDialog.vue";
import SkeletonBar from "bmo-ui/app/components/SkeletonBar.vue";
import SkeletonLine from "bmo-ui/app/components/SkeletonLine.vue";
import { countText } from "bmo-ui/app/domain/numbers";
import { askQuestion } from "bmo-ui/app/domain/question";

import NameDialog from "../../../components/theater/NameDialog.vue";
import TheaterFrame from "../../../components/theater/TheaterFrame.vue";
import { lengthClock } from "../../../domain/episodes";
import { FIRST_SPAN, shareRoad } from "../../../domain/share";
import { useShareSpans } from "../../../composables/useShareSpans";
import { useKeptScroll } from "../../../composables/useKeptScroll";
import { useRealm } from "../../../composables/useRealm";
import { useDialogFocus } from "../../../composables/useDialogFocus";
import { useTheater } from "../../../composables/useTheater";
import { useTheaterEvents } from "../../../composables/useTheaterEvents";

import type { DropdownMenuItem } from "@nuxt/ui";
import type { BarAction } from "bmo-ui/app/domain/tabs";
import type { Playlist } from "../../../../shared/types";

const scrollerRef = useTemplateRef<HTMLElement>("scroller");

const { t } = useI18n();
const { realm } = useRealm();
const store = useTheater();
const { playlists, playlistsRead, playlistsFailed } = store;

const chosen = ref<Playlist | null>(null);
const making = ref(false);
const renaming = ref(false);
const sharing = ref(false);
const refreshing = ref(false);

// The playlists in the service's order.
const shown = computed(() => playlists.value[realm.value]);

// The component library's page card laid out as a row: the mark, the name over the count, the length at the end.
const ROW_UI = {
  root: "rounded-md select-none active:bg-elevated",
  container: "flex min-h-11 flex-row items-center gap-3 p-2 sm:p-2 lg:flex",
  wrapper: "min-w-0 flex-1 flex-row items-center gap-3",
  leading: "mb-0 shrink-0",
  leadingIcon: "size-6 text-muted",
  body: "flex min-w-0 flex-1 flex-col",
  title: "truncate text-base font-normal text-nowrap",
  description: "mt-0 truncate text-sm text-muted tabular-nums text-nowrap"
} as const;
const actions = computed<BarAction[]>(() => [
  { id: "refresh", label: t("theater.action.refresh"), icon: "i-material-symbols-refresh", loading: refreshing.value, onSelect: () => void refresh() }
]);
const road = computed(() => shareRoad(store.shareRoad({ playlistId: chosen.value?.id ?? 0 })));
const spans = useShareSpans();

// The realm's playlists are read again every time the screen opens it, so what stands here was read for
// the reader standing here (`docs/design.md`, 「The console」).
watch(realm, (asked) => void store.openPlaylists(asked), { immediate: true });

function menuOf(playlist: Playlist): DropdownMenuItem[][] {
  const open = (which: { value: boolean }) => () => {
    chosen.value = playlist;
    which.value = true;
  };

  return [
    [
      { label: t("theater.action.rename"), icon: "i-material-symbols-edit-outline", onSelect: open(renaming) },
      { label: t("theater.action.share"), icon: "i-material-symbols-share-outline", onSelect: open(sharing) }
    ],
    [{ label: t("theater.action.delete"), icon: "i-material-symbols-delete-outline", color: "error" as const, onSelect: () => void remove(playlist) }]
  ];
}

async function make(name: string): Promise<void> {
  const made = await store.makePlaylist(realm.value, name);

  void navigateTo(`/theater/playlists/${made.id}`);
}

async function rename(name: string): Promise<void> {
  if (chosen.value) await store.renamePlaylist(chosen.value, name);
}

async function remove(playlist: Playlist): Promise<void> {
  if (await askQuestion({ title: t("theater.question.delete_playlist"), item: playlist.name, confirm: t("theater.action.delete") })) await store.deletePlaylist(playlist);
}

async function refresh(): Promise<void> {
  refreshing.value = true;

  try {
    await store.openPlaylists(realm.value);
  } finally {
    refreshing.value = false;
  }
}

// The share dialog is the layer's; where the focus goes as it comes and goes is said here.
useDialogFocus(sharing);

useKeptScroll(scrollerRef, () => playlistsRead.value[realm.value]);

useTheaterEvents(() => void store.openPlaylists(realm.value));
</script>
