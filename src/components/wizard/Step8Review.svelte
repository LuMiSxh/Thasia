<script lang="ts">
    import { wizard } from '$lib/wizard/state.svelte';
    import { formatAppError } from '$lib/errors';
    import { buildConvertOptions, buildVolumeEdits } from '$lib/wizard/payload';
    import { commands, type PipelinePlan } from '$types/bindings';
    import { Alert, Badge, FieldRow, Panel, PathDisplay, Spinner } from 'anasthasia';
    import WizardStep from './WizardStep.svelte';

    let {
        onNext,
        onBack,
        backDisabled = false,
    }: {
        onNext: () => void;
        onBack: () => void;
        nextDisabled?: boolean;
        backDisabled?: boolean;
    } = $props();

    let totalPages = $derived(
        wizard.pageEdits.reduce((acc, vol) => acc + vol.pages.filter((p) => !p.excluded).length, 0)
    );
    let excludedPages = $derived(
        wizard.pageEdits.reduce((acc, vol) => acc + vol.pages.filter((p) => p.excluded).length, 0)
    );
    let addedPages = $derived(
        wizard.pageEdits.reduce(
            (acc, vol) =>
                acc + vol.pages.filter((p) => p.customPath !== null && !p.excluded).length,
            0
        )
    );
    let pipelinePlan = $state<PipelinePlan | null>(null);
    let pipelineError = $state('');
    let pipelineRevision = 0;

    let imageRecipe = $derived.by(() => {
        const recipe = [wizard.imageFormat.toUpperCase()];
        if (wizard.imageFormat === 'avif') recipe.push(`${wizard.qualityProfile} detail`);
        if (wizard.maxWidth) recipe.push(`Max ${wizard.maxWidth}px`);
        if (wizard.forceReencode) recipe.push('Force re-encode');
        if (wizard.cleanTones) recipe.push('Tone cleanup');
        if (wizard.colorEnhance !== 'off') recipe.push(`${wizard.colorEnhance} color`);
        if (wizard.sharpen !== 'off') recipe.push('Sharpen');
        if (wizard.autoCrop)
            recipe.push(wizard.cropPadding ? `Crop +${wizard.cropPadding}px` : 'Auto crop');
        if (wizard.moireReduction) recipe.push('Moiré reduction');
        if (wizard.einkDither) recipe.push('E-ink');
        if (wizard.splitDoublePage) recipe.push('Split spreads');
        return recipe;
    });

    let packageRecipe = $derived([
        wizard.container.toUpperCase(),
        ...(wizard.container === 'epub' ? [wizard.direction.toUpperCase()] : []),
        wizard.bundle === 'flatten' ? 'Single volume' : 'Detected volumes',
    ]);

    let activeStageCount = $derived(
        pipelinePlan?.stages.filter((stage) => stage.enabled).length ?? 0
    );

    $effect(() => {
        const revision = ++pipelineRevision;
        pipelinePlan = null;
        commands
            .buildPipelinePlan(buildConvertOptions(wizard), buildVolumeEdits(wizard))
            .then((result) => {
                if (revision !== pipelineRevision) return;
                if (result.status === 'ok') {
                    pipelinePlan = result.data;
                    pipelineError = '';
                } else {
                    pipelinePlan = null;
                    pipelineError = formatAppError(result.error);
                }
            });
    });

    function validatePlan() {
        if (wizard.pageEdits.length === 0) return 'There are no volumes to convert.';
        const emptyVolume = wizard.pageEdits.find((volume) =>
            volume.pages.every((page) => page.excluded)
        );
        if (emptyVolume) return `Volume ${emptyVolume.volumeNum} has no included pages.`;
        if (pipelineError) return pipelineError;
        return pipelinePlan ? null : 'The conversion plan is still loading.';
    }
</script>

{#snippet pipelineActions()}
    {#if pipelinePlan}
        <Badge variant="accent">{activeStageCount} active</Badge>
    {/if}
{/snippet}

<WizardStep
    title="Review"
    description="Confirm your settings before converting."
    {onNext}
    {onBack}
    {backDisabled}
    nextLabel="Start Converting"
    nextVariant="primary"
    validate={validatePlan}
>
    <Panel
        label="Conversion"
        title={wizard.outputName}
        headingLevel={3}
        animate={false}
        class="shrink-0"
    >
        <div class="flex flex-col gap-4">
            <FieldRow
                label="Source"
                hint="Pages currently selected in the editor"
                orientation="vertical"
            >
                <PathDisplay class="w-full" value={wizard.sourcePath} />
            </FieldRow>

            <div class="border-t border-anasthasia-border pt-4">
                <FieldRow label="Destination" hint="Folder and output name" orientation="vertical">
                    <PathDisplay
                        class="w-full"
                        value={`${wizard.outputDir} / ${wizard.outputName}`}
                    />
                </FieldRow>
            </div>

            <div class="border-t border-anasthasia-border pt-4">
                <FieldRow
                    label="Image recipe"
                    hint="Applied from left to right where relevant"
                    orientation="vertical"
                >
                    <div class="flex flex-wrap gap-1.5">
                        {#each imageRecipe as item, index (item)}
                            <Badge variant={index === 0 ? 'accent' : 'default'}>{item}</Badge>
                        {/each}
                    </div>
                </FieldRow>
            </div>

            <div class="grid gap-4 border-t border-anasthasia-border pt-4 sm:grid-cols-2">
                <FieldRow label="Package" orientation="vertical">
                    <div class="flex flex-wrap gap-1.5">
                        {#each packageRecipe as item, index (item)}
                            <Badge variant={index === 0 ? 'accent' : 'default'}>{item}</Badge>
                        {/each}
                    </div>
                </FieldRow>
                <FieldRow label="Pages" orientation="vertical">
                    <div class="flex flex-wrap gap-1.5">
                        <Badge variant="mono">{totalPages} included</Badge>
                        {#if excludedPages}<Badge>{excludedPages} excluded</Badge>{/if}
                        {#if addedPages}<Badge variant="accent">{addedPages} added</Badge>{/if}
                        <Badge>{wizard.pageEdits.length} volumes</Badge>
                    </div>
                </FieldRow>
            </div>
        </div>
    </Panel>

    <Panel
        label="Pipeline"
        title="Processing recipe"
        headingLevel={3}
        actions={pipelineActions}
        animate={false}
        class="shrink-0"
    >
        {#if pipelinePlan}
            <div class="flex flex-col gap-4">
                {#each pipelinePlan.stages as stage (stage.id)}
                    <FieldRow
                        label={stage.label}
                        hint={stage.enabled ? 'Active for this conversion' : 'Skipped'}
                        orientation="vertical"
                        class={stage.enabled ? '' : 'opacity-60'}
                    >
                        <div class="flex flex-wrap gap-1.5">
                            {#each stage.steps as step (step.id)}
                                <Badge
                                    variant={step.enabled ? 'accent' : 'default'}
                                    class={step.enabled ? '' : 'opacity-70'}
                                >
                                    {step.label}
                                </Badge>
                            {/each}
                        </div>
                    </FieldRow>
                {/each}
            </div>
        {:else if pipelineError}
            <Alert variant="danger" title="Could not build the processing recipe">
                {pipelineError}
            </Alert>
        {:else}
            <div class="flex items-center gap-2 text-sm text-anasthasia-muted">
                <Spinner size="sm" label="Preparing processing recipe" />
                Preparing processing recipe…
            </div>
        {/if}
    </Panel>
</WizardStep>
