<script lang="ts">
    import {
        Alert,
        Badge,
        Button,
        FieldRow,
        Input,
        Panel,
        SegmentedControl,
        Toggle,
        softCollapse,
    } from 'anasthasia';
    import { IconChevronDown, IconChevronUp } from '@tabler/icons-svelte';
    import type { ColorEnhanceMode, QualityProfile, SharpenMode } from '$lib/wizard/state.svelte';

    interface Props {
        format: 'avif' | 'webp' | 'original';
        qualityProfile: QualityProfile;
        maxWidth: number | null;
        enableMaxWidth: boolean;
        forceReencode: boolean;
        cleanTones: boolean;
        colorEnhance: ColorEnhanceMode;
        sharpen: SharpenMode;
        autoCrop: boolean;
        cropPadding: number;
        moireReduction: boolean;
        einkDither: boolean;
        splitDoublePage: boolean;
    }

    let {
        format = $bindable(),
        qualityProfile = $bindable(),
        maxWidth = $bindable(),
        enableMaxWidth = $bindable(),
        forceReencode = $bindable(),
        cleanTones = $bindable(),
        colorEnhance = $bindable(),
        sharpen = $bindable(),
        autoCrop = $bindable(),
        cropPadding = $bindable(),
        moireReduction = $bindable(),
        einkDither = $bindable(),
        splitDoublePage = $bindable(),
    }: Props = $props();

    let advancedOpen = $state(false);

    const formatHint: Record<Props['format'], string> = {
        avif: 'Small reader-ready files with adjustable detail retention',
        webp: 'Faster encoding with broad reader support',
        original: 'Copies source images without processing them',
    };

    const qualityHint: Record<QualityProfile, string> = {
        high: 'Best for fine linework and gradients; largest files and longest encoding time',
        balanced: 'Good detail with smaller files and less encoding time',
        compact: 'Prioritizes file size; fine detail may look softer',
    };

    let activeTransforms = $derived.by(() => {
        const labels: string[] = [];
        if (forceReencode) labels.push('Re-encode');
        if (cleanTones) labels.push('Tone cleanup');
        if (colorEnhance !== 'off') labels.push(`${colorEnhance} color`);
        if (sharpen !== 'off') labels.push('Sharpen');
        if (autoCrop) labels.push(cropPadding ? `Crop +${cropPadding}px` : 'Auto crop');
        if (moireReduction) labels.push('Moiré reduction');
        if (einkDither) labels.push('E-ink');
        if (splitDoublePage) labels.push('Split spreads');
        return labels;
    });

    function selectFormat(value: Props['format']) {
        format = value;
        if (value !== 'original') return;

        enableMaxWidth = false;
        maxWidth = null;
        forceReencode = false;
        cleanTones = false;
        colorEnhance = 'off';
        sharpen = 'off';
        autoCrop = false;
        cropPadding = 0;
        moireReduction = false;
        einkDither = false;
        splitDoublePage = false;
        advancedOpen = false;
    }
</script>

{#snippet advancedActions()}
    {#if format === 'original'}
        <Badge>Unavailable</Badge>
    {:else}
        {#if activeTransforms.length > 0}
            <Badge variant="accent">
                {activeTransforms.length} active
            </Badge>
        {/if}
        <Button
            variant="ghost"
            size="sm"
            onclick={() => (advancedOpen = !advancedOpen)}
            aria-expanded={advancedOpen}
        >
            {advancedOpen ? 'Hide' : 'Configure'}
            {#if advancedOpen}<IconChevronUp size={14} />{:else}<IconChevronDown size={14} />{/if}
        </Button>
    {/if}
{/snippet}

<div class="flex flex-col gap-4">
    <Panel label="Encoding" title="Core output" headingLevel={3} animate={false}>
        <div class="flex flex-col gap-5">
            <FieldRow label="Image format" hint={formatHint[format]} orientation="vertical">
                <SegmentedControl
                    class="w-full"
                    ariaLabel="Image format"
                    options={[
                        { value: 'avif', label: 'AVIF' },
                        { value: 'webp', label: 'WebP' },
                        { value: 'original', label: 'Original' },
                    ]}
                    bind:value={format}
                    onchange={selectFormat}
                />
            </FieldRow>

            {#if format === 'avif'}
                <div transition:softCollapse>
                    <FieldRow
                        label="AVIF quality"
                        hint={qualityHint[qualityProfile]}
                        orientation="vertical"
                    >
                        <SegmentedControl
                            class="w-full"
                            ariaLabel="AVIF quality profile"
                            options={[
                                { value: 'high', label: 'High detail' },
                                { value: 'balanced', label: 'Balanced' },
                                { value: 'compact', label: 'Compact' },
                            ]}
                            bind:value={qualityProfile}
                        />
                    </FieldRow>
                </div>
            {/if}

            {#if format !== 'original'}
                <div class="border-t border-anasthasia-border pt-4">
                    <FieldRow
                        label="Maximum width"
                        hint="Downscale images wider than the selected pixel width"
                    >
                        <Toggle
                            bind:checked={enableMaxWidth}
                            aria-label="Limit image width"
                            onchange={(checked) => {
                                maxWidth = checked ? 1920 : null;
                            }}
                        />
                    </FieldRow>
                    {#if enableMaxWidth}
                        <div class="mt-3" transition:softCollapse>
                            <Input
                                type="number"
                                min="400"
                                max="4000"
                                step="100"
                                bind:value={maxWidth as number}
                                hint="Common values: 1200, 1440, 1920"
                            />
                        </div>
                    {/if}
                </div>
            {/if}
        </div>
    </Panel>

    <Panel
        label="Optional"
        title="Advanced processing"
        headingLevel={3}
        actions={advancedActions}
        animate={false}
    >
        {#if format === 'original'}
            <Alert variant="info" title="Original images stay untouched">
                Choose AVIF or WebP to resize, clean, enhance, or split source pages.
            </Alert>
        {:else if advancedOpen}
            <div class="flex flex-col gap-4" transition:softCollapse>
                <FieldRow
                    label="Force re-encode"
                    hint="Encode matching source formats instead of passing them through"
                >
                    <Toggle bind:checked={forceReencode} aria-label="Force re-encode" />
                </FieldRow>

                <div class="border-t border-anasthasia-border pt-4">
                    <FieldRow
                        label="Clean scan tones"
                        hint="Normalize near-white paper and near-black ink"
                    >
                        <Toggle bind:checked={cleanTones} aria-label="Clean scan tones" />
                    </FieldRow>
                </div>

                <div class="border-t border-anasthasia-border pt-4">
                    <FieldRow
                        label="Color enhancement"
                        hint={einkDither
                            ? 'Unavailable while e-ink processing is active'
                            : 'Lift contrast and color in faded scans'}
                        orientation="vertical"
                    >
                        <SegmentedControl
                            class="w-full"
                            ariaLabel="Color enhancement strength"
                            options={[
                                { value: 'off', label: 'Off' },
                                { value: 'mild', label: 'Mild' },
                                { value: 'balanced', label: 'Balanced' },
                                { value: 'strong', label: 'Strong' },
                            ]}
                            bind:value={colorEnhance}
                            disabled={einkDither}
                        />
                    </FieldRow>
                </div>

                <div class="border-t border-anasthasia-border pt-4">
                    <FieldRow label="Sharpen" hint="Apply a mild unsharp mask to soft pages">
                        <SegmentedControl
                            ariaLabel="Sharpening strength"
                            options={[
                                { value: 'off', label: 'Off' },
                                { value: 'mild', label: 'Mild' },
                            ]}
                            bind:value={sharpen}
                        />
                    </FieldRow>
                </div>

                <div class="border-t border-anasthasia-border pt-4">
                    <FieldRow label="Auto crop" hint="Remove white borders and margins">
                        <Toggle
                            bind:checked={autoCrop}
                            aria-label="Automatically crop whitespace"
                        />
                    </FieldRow>
                    {#if autoCrop}
                        <div class="mt-3" transition:softCollapse>
                            <Input
                                label="Padding after crop"
                                type="number"
                                min="0"
                                max="200"
                                step="5"
                                bind:value={cropPadding}
                                hint="Pixels restored around the detected content"
                            />
                        </div>
                    {/if}
                </div>

                <div class="border-t border-anasthasia-border pt-4">
                    <FieldRow
                        label="Moiré reduction"
                        hint="Reduce screentone interference patterns"
                    >
                        <Toggle bind:checked={moireReduction} aria-label="Reduce moiré patterns" />
                    </FieldRow>
                </div>

                <div class="border-t border-anasthasia-border pt-4">
                    <FieldRow label="E-ink processing" hint="Quantize pages to 16 grayscale levels">
                        <Toggle
                            bind:checked={einkDither}
                            aria-label="Apply e-ink processing"
                            onchange={(checked) => {
                                if (checked) colorEnhance = 'off';
                            }}
                        />
                    </FieldRow>
                </div>

                <div class="border-t border-anasthasia-border pt-4">
                    <FieldRow
                        label="Split double pages"
                        hint="Separate wide spreads into two pages in reading order"
                    >
                        <Toggle
                            bind:checked={splitDoublePage}
                            aria-label="Split double-page spreads"
                        />
                    </FieldRow>
                </div>
            </div>
        {:else if activeTransforms.length > 0}
            <div class="flex flex-wrap gap-1.5">
                {#each activeTransforms as transform (transform)}
                    <Badge>{transform}</Badge>
                {/each}
            </div>
        {:else}
            <p class="text-sm text-anasthasia-muted">
                No optional processing. Source pixels only pass through format conversion and
                resizing.
            </p>
        {/if}
    </Panel>
</div>
