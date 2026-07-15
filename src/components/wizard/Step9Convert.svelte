<script lang="ts">
    import { onMount, onDestroy } from 'svelte';
    import { wizard } from '$lib/wizard/state.svelte';
    import { formatAppError } from '$lib/errors';
    import { buildConvertOptions, buildVolumeEdits } from '$lib/wizard/payload';
    import {
        commands,
        events,
        type ConversionOutput,
        type ConversionSummary,
        type VolumeStatus,
    } from '$types/bindings';
    import { goto } from '$app/navigation';
    import { resolve } from '$app/paths';
    import { Alert, Badge, Button, Card, Panel, ProgressBar } from 'anasthasia';
    import { registerShortcuts } from '$lib/keyhint.svelte';
    import { SvelteMap } from 'svelte/reactivity';
    import {
        IconArrowLeft,
        IconCheck,
        IconX,
        IconRefresh,
        IconPlayerStop,
        IconFolderOpen,
    } from '@tabler/icons-svelte';
    import WizardStep from './WizardStep.svelte';

    let { onBack }: { onNext: () => void; onBack: () => void } = $props();

    type VolumeProgress = {
        name: string;
        current: number;
        total: number;
        result?: VolumeStatus;
        error?: string;
        elapsedSecs: number;
        pagesPerSec: number;
        estimatedRemainingSecs: number | null;
        inputBytes: number;
        outputBytes: number;
        passthroughPages: number;
        encodedPages: number;
    };

    let status = $state<'idle' | 'converting' | 'done' | 'partial' | 'cancelled' | 'error'>('idle');
    let volumeMap = new SvelteMap<number, VolumeProgress>();
    let errorMessage = $state('');
    let cancelError = $state('');
    let openError = $state('');
    let elapsed = $state(0);
    let liveElapsed = $state(0);
    let startedAt = 0;
    let timer: ReturnType<typeof setInterval> | undefined;
    let resultStats = $state<{
        totalPages: number;
        successful: number;
        failed: number;
        inputBytes: number;
        outputBytes: number;
        passthroughPages: number;
        encodedPages: number;
        fetchMs: number;
        decodeMs: number;
        transformMs: number;
        encodeMs: number;
        outputs: ConversionOutput[];
    } | null>(null);

    let unlisteners: Array<() => void> = [];
    let cleanupKb: (() => void) | undefined;

    onMount(async () => {
        unlisteners.push(
            await events.volumeStartEvent.listen((e) => {
                volumeMap.set(e.payload.volume_num, {
                    name: e.payload.volume_name,
                    current: 0,
                    total: 0,
                    elapsedSecs: 0,
                    pagesPerSec: 0,
                    estimatedRemainingSecs: null,
                    inputBytes: 0,
                    outputBytes: 0,
                    passthroughPages: 0,
                    encodedPages: 0,
                });
            })
        );
        unlisteners.push(
            await events.imageProgressEvent.listen((e) => {
                const existing = volumeMap.get(e.payload.volume_num);
                if (existing) {
                    volumeMap.set(e.payload.volume_num, {
                        ...existing,
                        current: e.payload.current,
                        total: e.payload.total,
                        elapsedSecs: e.payload.elapsed_secs,
                        pagesPerSec: e.payload.pages_per_sec,
                        estimatedRemainingSecs: e.payload.estimated_remaining_secs,
                        inputBytes: e.payload.input_bytes,
                        outputBytes: e.payload.output_bytes,
                        passthroughPages: e.payload.passthrough_pages,
                        encodedPages: e.payload.encoded_pages,
                    });
                }
            })
        );
        unlisteners.push(
            await events.volumeCompleteEvent.listen((e) => {
                const existing = volumeMap.get(e.payload.volume_num);
                if (existing) {
                    volumeMap.set(e.payload.volume_num, {
                        ...existing,
                        result: e.payload.status,
                        error: e.payload.error ?? undefined,
                    });
                }
            })
        );

        cleanupKb = registerShortcuts([
            [
                'enter',
                () => {
                    if (status === 'done' || status === 'partial') startOver();
                    return true;
                },
            ],
        ]);

        status = 'converting';
        wizard.converting = true;
        startedAt = performance.now();
        timer = setInterval(() => {
            if (status === 'converting') liveElapsed = (performance.now() - startedAt) / 1000;
        }, 500);
        try {
            const result = await commands.convert(
                buildConvertOptions(wizard),
                buildVolumeEdits(wizard)
            );
            if (result.status === 'error') {
                status = 'error';
                errorMessage = formatAppError(result.error);
            } else {
                applySummary(result.data);
            }
        } catch (e) {
            status = 'error';
            errorMessage = formatAppError(e);
        } finally {
            if (timer) {
                clearInterval(timer);
                timer = undefined;
            }
            wizard.converting = false;
        }
    });

    onDestroy(() => {
        unlisteners.forEach((u) => u());
        cleanupKb?.();
        if (timer) clearInterval(timer);
        wizard.converting = false;
    });

    function applySummary(summary: ConversionSummary) {
        elapsed = summary.duration_secs;
        liveElapsed = summary.duration_secs;
        resultStats = {
            totalPages: summary.total_pages,
            successful: summary.successful,
            failed: summary.failed,
            inputBytes: summary.input_bytes,
            outputBytes: summary.output_bytes,
            passthroughPages: summary.passthrough_pages,
            encodedPages: summary.encoded_pages,
            fetchMs: summary.fetch_ms,
            decodeMs: summary.decode_ms,
            transformMs: summary.transform_ms,
            encodeMs: summary.encode_ms,
            outputs: summary.outputs,
        };
        status =
            summary.status === 'cancelled'
                ? 'cancelled'
                : summary.status === 'completed_with_failures'
                  ? 'partial'
                  : 'done';
    }

    function startOver() {
        wizard.reset();
        goto(resolve('/'));
    }

    async function openOutput() {
        openError = '';
        const result = await commands.openLastOutput();
        if (result.status === 'error') openError = formatAppError(result.error);
    }

    let cancelling = $state(false);
    async function cancel() {
        if (cancelling) return;
        cancelling = true;
        cancelError = '';
        try {
            const result = await commands.cancelConversion();
            if (result.status === 'error') {
                cancelError = formatAppError(result.error);
                cancelling = false;
            }
        } catch (error) {
            cancelError = formatAppError(error);
            cancelling = false;
        }
    }

    let doneCount = $derived(
        resultStats?.successful ??
            [...volumeMap.values()].filter((v) => v.result === 'completed').length
    );
    let failedCount = $derived(
        resultStats?.failed ?? [...volumeMap.values()].filter((v) => v.result === 'failed').length
    );
    let currentPages = $derived([...volumeMap.values()].reduce((acc, v) => acc + v.current, 0));
    let totalPages = $derived([...volumeMap.values()].reduce((acc, v) => acc + v.total, 0));
    let pagesPerSec = $derived(currentPages / Math.max(liveElapsed, 0.001));
    let remainingSecs = $derived(
        totalPages > currentPages && pagesPerSec > 0
            ? (totalPages - currentPages) / pagesPerSec
            : null
    );

    let title = $derived(
        status === 'done'
            ? 'Conversion complete'
            : status === 'partial'
              ? 'Conversion finished with errors'
              : status === 'cancelled'
                ? 'Conversion cancelled'
                : status === 'error'
                  ? 'Conversion failed'
                  : 'Converting…'
    );
    let description = $derived(
        status === 'done'
            ? `${doneCount} volume${doneCount !== 1 ? 's' : ''} written in ${elapsed.toFixed(1)}s`
            : status === 'partial'
              ? `${doneCount} written · ${failedCount} failed · ${elapsed.toFixed(1)}s`
              : status === 'cancelled'
                ? doneCount > 0
                    ? `Stopped after writing ${doneCount} volume${doneCount !== 1 ? 's' : ''}`
                    : 'No output was committed'
                : status === 'error'
                  ? 'An error occurred during conversion'
                  : 'Processing pages and packaging output…'
    );
    let extraHints = $derived(
        status === 'done' || status === 'partial'
            ? ([['enter', 'Start over']] as [string, string][])
            : []
    );

    function formatDuration(seconds: number | null | undefined) {
        if (seconds == null || !Number.isFinite(seconds)) return '—';
        if (seconds < 60) return `${Math.max(0, seconds).toFixed(0)}s`;
        const minutes = Math.floor(seconds / 60);
        const rest = Math.round(seconds % 60);
        return `${minutes}m ${rest.toString().padStart(2, '0')}s`;
    }

    function formatBytes(bytes: number) {
        if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
        const units = ['B', 'KB', 'MB', 'GB'];
        let value = bytes;
        let unit = 0;
        while (value >= 1024 && unit < units.length - 1) {
            value /= 1024;
            unit += 1;
        }
        return `${value.toFixed(value >= 10 || unit === 0 ? 0 : 1)} ${units[unit]}`;
    }

    function formatRate(value: number) {
        if (!Number.isFinite(value) || value <= 0) return '—';
        return `${value.toFixed(value >= 10 ? 1 : 2)} pages/s`;
    }
</script>

<WizardStep {title} {description} {extraHints} showFooter>
    {#if status === 'converting' || status === 'done' || status === 'partial' || status === 'cancelled'}
        <div class="grid gap-2 sm:grid-cols-4">
            <Card class="px-3 py-2">
                <p class="text-xs text-anasthasia-muted">Elapsed</p>
                <p class="text-sm font-semibold">{formatDuration(liveElapsed || elapsed)}</p>
            </Card>
            <Card class="px-3 py-2">
                <p class="text-xs text-anasthasia-muted">Remaining</p>
                <p class="text-sm font-semibold">
                    {status === 'converting' ? formatDuration(remainingSecs) : '—'}
                </p>
            </Card>
            <Card class="px-3 py-2">
                <p class="text-xs text-anasthasia-muted">Progress</p>
                <p class="text-sm font-semibold">{currentPages}/{totalPages || currentPages}</p>
            </Card>
            <Card class="px-3 py-2">
                <p class="text-xs text-anasthasia-muted">Speed</p>
                <p class="text-sm font-semibold">{formatRate(pagesPerSec)}</p>
            </Card>
        </div>
    {/if}

    {#if volumeMap.size > 0}
        <Panel
            label="Volumes"
            title={`${doneCount + failedCount} of ${volumeMap.size} finished`}
            headingLevel={3}
            animate={false}
        >
            <div class="divide-y divide-anasthasia-border">
                {#each [...volumeMap.entries()] as [_num, vol], i (_num)}
                    <div
                        class="flex flex-col gap-2 {i === 0
                            ? 'pb-3'
                            : i === volumeMap.size - 1
                              ? 'pt-3'
                              : 'py-3'}"
                    >
                        <div class="flex items-center justify-between">
                            <span class="text-sm font-medium">{vol.name}</span>
                            <Badge
                                variant={vol.result === 'completed'
                                    ? 'success'
                                    : vol.result === 'failed'
                                      ? 'danger'
                                      : vol.result === 'cancelled'
                                        ? 'warning'
                                        : 'default'}
                            >
                                {#if vol.result === 'completed'}
                                    <IconCheck size={12} /> Done
                                {:else if vol.result === 'failed'}
                                    <IconX size={12} /> Failed
                                {:else if vol.result === 'cancelled'}
                                    <IconPlayerStop size={12} /> Cancelled
                                {:else}
                                    {vol.current}/{vol.total}
                                {/if}
                            </Badge>
                        </div>
                        <ProgressBar
                            label={`${vol.name} conversion progress`}
                            value={vol.total ? vol.current / vol.total : 0}
                            variant={vol.result === 'completed'
                                ? 'success'
                                : vol.result === 'failed'
                                  ? 'danger'
                                  : 'accent'}
                            class="h-1.5"
                        />
                        {#if vol.current > 0 && !vol.result}
                            <div class="flex justify-between text-xs text-anasthasia-muted">
                                <span>{formatRate(vol.pagesPerSec)}</span>
                                <span>ETA {formatDuration(vol.estimatedRemainingSecs)}</span>
                            </div>
                        {/if}
                        {#if vol.error}
                            <p class="text-xs text-red-400">{vol.error}</p>
                        {/if}
                    </div>
                {/each}
            </div>
        </Panel>
    {/if}

    {#if resultStats && resultStats.outputs.length > 0}
        <Panel
            label="Output"
            title={`${resultStats.outputs.length} volume${resultStats.outputs.length === 1 ? '' : 's'} written`}
            headingLevel={3}
            animate={false}
        >
            <div class="grid gap-2 sm:grid-cols-3">
                <Card class="bg-anasthasia-bg px-3 py-2">
                    <p class="text-xs text-anasthasia-muted">Input</p>
                    <p class="text-sm font-semibold">{formatBytes(resultStats.inputBytes)}</p>
                </Card>
                <Card class="bg-anasthasia-bg px-3 py-2">
                    <p class="text-xs text-anasthasia-muted">Encoded</p>
                    <p class="text-sm font-semibold">{formatBytes(resultStats.outputBytes)}</p>
                </Card>
                <Card class="bg-anasthasia-bg px-3 py-2">
                    <p class="text-xs text-anasthasia-muted">Pages</p>
                    <p class="text-sm font-semibold">
                        {resultStats.totalPages} total
                    </p>
                    <div class="mt-1 flex flex-wrap gap-1">
                        <Badge>{resultStats.encodedPages} encoded</Badge>
                        <Badge>{resultStats.passthroughPages} passthrough</Badge>
                    </div>
                </Card>
            </div>
            <div class="mt-3 divide-y divide-anasthasia-border border-t border-anasthasia-border">
                {#each resultStats.outputs as output (output.volume_num)}
                    <div class="flex min-w-0 items-center gap-3 py-3">
                        <span class="w-24 flex-shrink-0 truncate text-sm font-medium">
                            {output.volume_name}
                        </span>
                        <span
                            class="min-w-0 flex-1 truncate font-mono text-xs text-anasthasia-muted"
                            title={output.path}
                        >
                            {output.path}
                        </span>
                    </div>
                {/each}
            </div>
        </Panel>
    {/if}

    {#if status === 'partial'}
        <Alert variant="warning" title="Some volumes failed">
            Completed volumes were kept. Review the failed volume above, then go back to adjust and
            retry.
        </Alert>
    {:else if status === 'cancelled'}
        <Alert variant="warning" title="Stopped safely">
            Finished volumes were kept; the in-progress volume was discarded.
        </Alert>
    {/if}

    {#if openError}
        <Alert variant="danger" title="Could not open output">{openError}</Alert>
    {/if}

    {#if cancelError}
        <Alert variant="danger" title="Could not stop conversion">{cancelError}</Alert>
    {/if}

    {#if status === 'error'}
        <Alert variant="danger" title="Failed">{errorMessage}</Alert>
    {/if}

    {#snippet footer()}
        <div class="flex flex-shrink-0 gap-2 border-t border-anasthasia-border px-5 py-4">
            {#if status === 'converting'}
                <Button
                    variant="danger"
                    onclick={cancel}
                    loading={cancelling}
                    loadingLabel="Stopping…"
                    class="ml-auto"
                >
                    <IconPlayerStop size={15} /> Cancel
                </Button>
            {:else if status === 'error' || status === 'cancelled'}
                <Button onclick={onBack}><IconArrowLeft size={15} /> Back</Button>
                {#if resultStats && resultStats.outputs.length > 0}
                    <Button onclick={openOutput} class="ml-auto">
                        <IconFolderOpen size={15} /> Open output
                    </Button>
                {/if}
            {:else if status === 'done' || status === 'partial'}
                <Button onclick={openOutput} disabled={!resultStats?.outputs.length}>
                    <IconFolderOpen size={15} /> Open output
                </Button>
                <Button variant="primary" onclick={startOver}>
                    <IconRefresh size={15} /> Start over
                </Button>
            {/if}
        </div>
    {/snippet}
</WizardStep>
