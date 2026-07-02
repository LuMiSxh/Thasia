<script lang="ts">
    import { slide } from 'svelte/transition';
    import { cubicInOut } from 'svelte/easing';
    import { duration, Input, SegmentedControl, Toggle } from 'anasthasia';
    import {
        IconColorSwatch,
        IconEraser,
        IconFocus2,
        IconPhoto,
        IconRefresh,
        IconRuler,
        IconCrop,
        IconWaveSine,
        IconBook,
        IconColumns2,
    } from '@tabler/icons-svelte';
    import type { ColorEnhanceMode, SharpenMode } from '$lib/wizard/state.svelte';

    interface Props {
        format: 'avif' | 'webp' | 'original';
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

    const collapse = { duration: duration.base, easing: cubicInOut };

    const formatHint: Record<Props['format'], string> = {
        avif: 'Best compression, slower — ideal for archiving',
        webp: 'Good compression, widely supported',
        original: 'No re-encoding — fastest, preserves originals',
    };

    $effect(() => {
        if (format === 'original') {
            forceReencode = false;
            cleanTones = false;
            colorEnhance = 'off';
            sharpen = 'off';
        }
    });
</script>

<div class="overflow-hidden rounded-xl border border-anasthasia-border bg-anasthasia-surface">
    <div class="border-b border-anasthasia-border bg-anasthasia-panel px-4 py-2.5">
        <span class="text-[10px] font-bold tracking-widest text-anasthasia-muted uppercase">
            Encoding
        </span>
    </div>

    <!-- Format -->
    <div class="flex flex-col gap-2.5 px-4 py-3">
        <div class="flex items-center gap-2">
            <IconPhoto size={14} class="flex-shrink-0 text-anasthasia-muted" />
            <span class="text-sm font-medium">Format</span>
        </div>
        <SegmentedControl
            ariaLabel="Image format"
            options={[
                { value: 'avif', label: 'AVIF' },
                { value: 'webp', label: 'WebP' },
                { value: 'original', label: 'Original' },
            ]}
            bind:value={format}
        />
        <p class="text-xs text-anasthasia-muted">{formatHint[format]}</p>
    </div>

    <div class="mx-4 border-t border-anasthasia-border"></div>

    <!-- Re-encode -->
    <div class="flex items-center justify-between gap-3 px-4 py-3">
        <div class="flex items-center gap-2">
            <IconRefresh size={14} class="flex-shrink-0 text-anasthasia-muted" />
            <div>
                <div class="text-sm font-medium">Force re-encode</div>
                <div class="text-xs text-anasthasia-muted">
                    Do not pass through matching formats
                </div>
            </div>
        </div>
        <Toggle
            bind:checked={forceReencode}
            disabled={format === 'original'}
            aria-label="Force re-encode"
        />
    </div>

    <div class="mx-4 border-t border-anasthasia-border"></div>

    <!-- Cleanup -->
    <div class="flex items-center justify-between gap-3 px-4 py-3">
        <div class="flex items-center gap-2">
            <IconEraser size={14} class="flex-shrink-0 text-anasthasia-muted" />
            <div>
                <div class="text-sm font-medium">Clean scan tones</div>
                <div class="text-xs text-anasthasia-muted">Normalize paper white and ink black</div>
            </div>
        </div>
        <Toggle
            bind:checked={cleanTones}
            disabled={format === 'original'}
            aria-label="Clean scan tones"
        />
    </div>

    <div class="mx-4 border-t border-anasthasia-border"></div>

    <!-- Enhance -->
    <div class="flex flex-col gap-2.5 px-4 py-3">
        <div class="flex items-center gap-2">
            <IconColorSwatch size={14} class="flex-shrink-0 text-anasthasia-muted" />
            <div>
                <div class="text-sm font-medium">Color enhance</div>
                <div class="text-xs text-anasthasia-muted">Lift faded color scans</div>
            </div>
        </div>
        <SegmentedControl
            ariaLabel="Color enhancement strength"
            options={[
                { value: 'off', label: 'Off' },
                { value: 'mild', label: 'Mild' },
                { value: 'balanced', label: 'Balanced' },
                { value: 'strong', label: 'Strong' },
            ]}
            bind:value={colorEnhance}
            disabled={format === 'original'}
        />
    </div>

    <div class="mx-4 border-t border-anasthasia-border"></div>

    <div class="flex flex-col gap-2.5 px-4 py-3">
        <div class="flex items-center gap-2">
            <IconFocus2 size={14} class="flex-shrink-0 text-anasthasia-muted" />
            <div>
                <div class="text-sm font-medium">Sharpen</div>
                <div class="text-xs text-anasthasia-muted">Mild unsharp mask for soft scans</div>
            </div>
        </div>
        <SegmentedControl
            ariaLabel="Sharpening strength"
            options={[
                { value: 'off', label: 'Off' },
                { value: 'mild', label: 'Mild' },
            ]}
            bind:value={sharpen}
            disabled={format === 'original'}
        />
    </div>

    <div class="mx-4 border-t border-anasthasia-border"></div>

    <!-- Max width -->
    <div class="flex flex-col gap-2.5 px-4 py-3">
        <div class="flex items-center justify-between">
            <div class="flex items-center gap-2">
                <IconRuler size={14} class="flex-shrink-0 text-anasthasia-muted" />
                <div>
                    <div class="text-sm font-medium">Max Width</div>
                    <div class="text-xs text-anasthasia-muted">Downscale wider images (px)</div>
                </div>
            </div>
            <Toggle
                bind:checked={enableMaxWidth}
                aria-label="Limit image width"
                onchange={(v) => {
                    maxWidth = v ? 1920 : null;
                }}
            />
        </div>
        {#if enableMaxWidth}
            <div transition:slide={collapse}>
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

    <div class="mx-4 border-t border-anasthasia-border"></div>

    <!-- Auto Crop -->
    <div class="flex flex-col gap-2.5 px-4 py-3">
        <div class="flex items-center justify-between">
            <div class="flex items-center gap-2">
                <IconCrop size={14} class="flex-shrink-0 text-anasthasia-muted" />
                <div>
                    <div class="text-sm font-medium">Auto Crop</div>
                    <div class="text-xs text-anasthasia-muted">
                        Remove white borders and margins
                    </div>
                </div>
            </div>
            <Toggle
                bind:checked={autoCrop}
                disabled={format === 'original'}
                aria-label="Automatically crop whitespace"
            />
        </div>
        {#if autoCrop}
            <div transition:slide={collapse}>
                <Input
                    type="number"
                    min="0"
                    max="200"
                    step="5"
                    bind:value={cropPadding}
                    hint="Padding to restore after crop (px)"
                />
            </div>
        {/if}
    </div>

    <div class="mx-4 border-t border-anasthasia-border"></div>

    <!-- Moire Reduction -->
    <div class="flex items-center justify-between gap-3 px-4 py-3">
        <div class="flex items-center gap-2">
            <IconWaveSine size={14} class="flex-shrink-0 text-anasthasia-muted" />
            <div>
                <div class="text-sm font-medium">Moire Reduction</div>
                <div class="text-xs text-anasthasia-muted">Reduce screentone artefacts</div>
            </div>
        </div>
        <Toggle
            bind:checked={moireReduction}
            disabled={format === 'original'}
            aria-label="Reduce moire patterns"
        />
    </div>

    <div class="mx-4 border-t border-anasthasia-border"></div>

    <!-- E-Ink Dither -->
    <div class="flex items-center justify-between gap-3 px-4 py-3">
        <div class="flex items-center gap-2">
            <IconBook size={14} class="flex-shrink-0 text-anasthasia-muted" />
            <div>
                <div class="text-sm font-medium">E-Ink Dither</div>
                <div class="text-xs text-anasthasia-muted">Optimize for e-readers (16 levels)</div>
            </div>
        </div>
        <Toggle
            bind:checked={einkDither}
            disabled={format === 'original'}
            aria-label="Apply e-ink dithering"
        />
    </div>

    <div class="mx-4 border-t border-anasthasia-border"></div>

    <!-- Split Double Page -->
    <div class="flex items-center justify-between gap-3 px-4 py-3">
        <div class="flex items-center gap-2">
            <IconColumns2 size={14} class="flex-shrink-0 text-anasthasia-muted" />
            <div>
                <div class="text-sm font-medium">Split Double Page</div>
                <div class="text-xs text-anasthasia-muted">
                    Separate wide spreads into left/right pages
                </div>
            </div>
        </div>
        <Toggle
            bind:checked={splitDoublePage}
            disabled={format === 'original'}
            aria-label="Split double-page spreads"
        />
    </div>
</div>
