/**
 * Live microphone waveform for live conversation.
 *
 * The shell forwards `live:level` mic levels (0..1 RMS) from the room client;
 * the bars grow with the incoming voice so the person can see that their
 * microphone is actually reaching Ruoxi, even before the first transcript
 * arrives. Ember is the microphone; blue is Ruoxi speaking; sky is thinking.
 */
const BAR_WEIGHTS = [0.55, 0.82, 1, 0.74, 0.48];
const STAGE_WEIGHTS = [0.42, 0.7, 0.88, 0.64, 1, 0.72, 0.9, 0.62, 0.4];

function weightsFor(count: number): number[] {
  if (count <= 0) return [];
  if (count === 5) return BAR_WEIGHTS;
  if (count === 9) return STAGE_WEIGHTS;
  return Array.from({ length: count }, (_, index) => {
    const phase = ((index + 1) / (count + 1)) * Math.PI;
    return 0.38 + Math.sin(phase) * 0.62;
  });
}

export default function LiveVoiceWave({
  level = 0,
  active = false,
  bars = 5,
  tone = "mic",
}: {
  level?: number;
  active?: boolean;
  bars?: number;
  tone?: "mic" | "speaking" | "thinking";
}) {
  const clamped = Math.max(0, Math.min(1, Number.isFinite(level) ? level : 0));
  const effective = active ? clamped : 0;
  const weights = weightsFor(bars);
  return (
    <span
      data-live-wave
      data-mic-level={effective.toFixed(2)}
      data-active={active ? "true" : "false"}
      data-tone={tone}
      aria-hidden="true"
      className={`live-wave tone-${tone}${active ? " is-active" : ""}`}
    >
      {weights.map((weight, index) => {
        const amplitude = bars > 5 ? 30 : 13;
        const height = Math.max(3, Math.round(3 + effective * weight * amplitude));
        return (
          <i
            key={index}
            className="live-wave-bar"
            style={{ height: `${height}px`, animationDelay: `${index * 90}ms` }}
          />
        );
      })}
    </span>
  );
}
