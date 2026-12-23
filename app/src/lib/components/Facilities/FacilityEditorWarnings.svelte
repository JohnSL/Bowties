<script lang="ts">
  /**
   * FacilityEditorWarnings — a facility's warnings inside its editor: the same list the
   * cards show, in the editor wording, with what Done does to each board value (the join of
   * the facility's mismatches with the edits the editor's latest check says Done stages).
   * Used by both facility editors, one placement each: the top block (warnings about no part,
   * and about a part the editor does not show), a part's own warnings (`part`, shown at the
   * signal or block), and the list of board values Done changes back (`doneChanges`, beside Done).
   */
  import type { ComposedEdit } from '$lib/api/signaling';
  import { effectiveLayoutStore, type FacilityWarning } from '$lib/layout';
  import { boardOutcomeFor, boardOverwrites } from '$lib/utils/boardOverwrites';
  import { explainedByEditor, splitWarningsByPart, withoutResolvedByEdit, type PartHolds } from '$lib/utils/facilityWarningParts';
  import FacilityWarningList from './FacilityWarningList.svelte';

  let { facilityId, edits, show = 'general', partIds = [], partId, select, holds }: {
    facilityId: string;
    edits: ComposedEdit[];
    show?: 'general' | 'part' | 'doneChanges';
    /** `general`: the parts the editor shows at the part; their warnings are not repeated at the top. */
    partIds?: readonly string[];
    /** `part`: the part whose warnings to show. */
    partId?: string;
    /** `part`: narrow the part's warnings (for example to the selected lamp). */
    select?: (warning: FacilityWarning) => boolean;
    /** Where the editor holds each part's output: a pin clash the edit moves off is not shown. */
    holds?: PartHolds;
  } = $props();

  const all = $derived(
    withoutResolvedByEdit(effectiveLayoutStore.facilityWarnings(facilityId).filter((warning) => !explainedByEditor(warning)), holds),
  );
  const split = $derived(splitWarningsByPart(all, show === 'part' && partId ? [partId] : partIds));
  const warnings = $derived(
    show === 'general' ? split.general
      : show === 'part' ? (split.byPart.get(partId ?? '') ?? []).filter((warning) => select?.(warning) ?? true)
      : all,
  );
  const overwrites = $derived(boardOverwrites(effectiveLayoutStore.mismatchesForFacility(facilityId), edits));
</script>

<FacilityWarningList
  {warnings}
  outcomes={(warning) => boardOutcomeFor(overwrites, warning)}
  editor
  section={show === 'doneChanges' ? 'doneChanges' : 'warnings'}
/>
