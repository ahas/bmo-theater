<template>
  <!-- A list of episodes while it is read: each row a poster and two lines, as the row it stands for. -->
  <ContentSkeleton :list-class="props.listClass" :rows="props.rows" :label="$t('theater.status.episodes_loading')">
    <div class="flex items-center gap-3 px-4 py-2">
      <SkeletonBar class="aspect-video shrink-0 rounded-md sm:w-36" :class="props.posterWidth" />
      <div class="flex flex-1 flex-col gap-1"><SkeletonLine size="base" width="w-2/3" /><SkeletonLine width="w-1/3" /></div>
    </div>
  </ContentSkeleton>
</template>

<script setup lang="ts">
import ContentSkeleton from "bmo-ui/app/components/ContentSkeleton.vue";
import SkeletonBar from "bmo-ui/app/components/SkeletonBar.vue";
import SkeletonLine from "bmo-ui/app/components/SkeletonLine.vue";

interface Props {
  rows: number;
  listClass?: string;
  /** The poster's width on a phone, a whole class name. */
  posterWidth?: "w-20" | "w-24";
}

const props = withDefaults(defineProps<Props>(), { listClass: "flex flex-col", posterWidth: "w-24" });
</script>
