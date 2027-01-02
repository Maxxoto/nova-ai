/**
 * Live microphone waveform for the live-conversation band.
 *
 * The shell forwards `live:level` mic levels (0..1 RMS) from the room client;
 * the bars grow with the incoming voice so the person can see that their
 * microphone is actually reaching Ruoxi, even before the first transcript
 * arrives. While the session is active each bar also pulses subtly so the
 * control reads as alive even in silence.
 */
const BAR_WEIGHTS = [0.55, 0.82, 1, 0.74, 0.48];

export default function LiveVoiceWave({
  level = 0,
  active = false,
}: {
  level?: number;
  active?: boolean;
}) {
  const clamped = Math.max(0, Math.min(1, Number.isFinite(level) ? level : 0));
  const effective = active ? clamped : 0;
  return (
    <span
      data-live-wave
      data-mic-level={effective.toFixed(2)}
      data-active={active ? "true" : "false"}
      aria-hidden="true"
      className={`live-wave${active ? " is-active" : ""}`}
    >
      {BAR_WEIGHTS.map((weight, index) => {
        const height = Math.max(3, Math.round(3 + effective * weight * 13));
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
