<template>
  <v-card>
    <v-card-title>Trainer Options</v-card-title>
    <v-card-text class="pb-2">
      <div class="d-flex ga-2">
        <v-checkbox
          v-model="trainerSettings.use4xFonts"
          label="Use 4x Fonts"
        />
        <div class="d-flex ga-1 align-center">
          <v-checkbox
            v-model="trainerSettings.disableDirectInput"
            label="Disable DirectInput"
          />
          <DisableDirectInputTooltip />
        </div>
      </div>
      <FovSelectorRow :form-is-loading="formIsLoading" />
      <div class="d-flex ga-1 align-center">
        <v-checkbox
          v-model="trainerSettings.enableLogging"
          label="Enable logging"
        />
        <EnableLoggingTooltip />
        <v-checkbox
          v-model="trainerSettings.enableCustomControls"
          label="Custom controls"
        />
      </div>
      <v-checkbox
        v-model="trainerSettings.makeGhostsOpaque"
        label="Make replay ghosts opaque"
      />
      <div class="d-flex ga-1 align-center">
        <v-checkbox
          v-model="trainerSettings.matchGhostSoundsToCharacter"
          label="Match ghost sounds to character"
        />
        <GhostSoundsTooltip />
      </div>
      <div class="d-flex ga-2">
        <v-checkbox
          v-model="trainerSettings.hideBlinkingR"
          label="Hide blinking R"
        />
        <div class="d-flex ga-1 align-center">
          <v-checkbox
            v-model="trainerSettings.showReplaySpeed"
            label="Show replay speed"
          />
        </div>
      </div>
      <v-divider class="my-1" />
      <div class="d-flex ga-1 align-center">
        <v-checkbox
          v-model="trainerSettings.enableTas"
          label="Enable TAS"
        />
        <v-tooltip
          text="Inject TAS_Helper.dll for tool-assisted speedrun recording/playback"
          location="bottom"
        >
          <template #activator="{ props }">
            <v-icon
              :icon="mdiInformation"
              class="text-medium-emphasis"
              v-bind="props"
            />
          </template>
        </v-tooltip>
      </div>
    </v-card-text>
  </v-card>
</template>

<script setup lang="ts">
import { mdiInformation } from "@mdi/js";
import { useTrainerUISettingsStore } from "@/stores/trainerSettings";
import EnableLoggingTooltip from "./EnableLoggingTooltip.vue";
import FovSelectorRow from "./FovSelectorRow.vue";
import GhostSoundsTooltip from "./GhostSoundsTooltip.vue";
const { trainerSettings } = useTrainerUISettingsStore();

const { formIsLoading } = defineProps<{ formIsLoading: boolean }>();
</script>
