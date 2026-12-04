"""Render a local stereo audition from Procar WAVs and the procar_trace example's CSV."""
import argparse
from pathlib import Path

import numpy as np
from scipy.io import wavfile
from scipy.signal import resample_poly, welch


def engine_tone(pcm, rate, band):
    # The strongest shared engine order persists across all four recordings.
    frequency, power = welch(pcm, rate, axis=0, nperseg=16384)
    selected = (frequency >= band[0]) & (frequency <= band[1])
    return frequency[selected][np.argmax(power[selected].sum(axis=1))]


def render(folder):
    trace = np.genfromtxt(folder / "trace.csv", delimiter=",", names=True)
    rate = 96000
    t = np.arange(round(trace["seconds"][-1] * rate)) / rate
    rpm = np.interp(t, trace["seconds"], trace["rpm"])
    load = np.clip(np.interp(t, trace["seconds"], trace["engine_nm"]) / 270, 0, 1)
    # Anchor the low-power recording at the preset's 3200 RPM; match the other
    # loops by their measured common tone to avoid dissonance during crossfades.
    layers = {}
    for key, band in [('on_low', (190, 225)), ('off_lower', (190, 225)),
                      ('on_midhigh', (345, 375)), ('off_midhigh', (363, 393))]:
        sample_rate, pcm = wavfile.read(folder / (key + ".wav"))
        if pcm.dtype != np.float32 or pcm.ndim != 2 or pcm.shape[1] != 2:
            raise ValueError(f"Expected stereo floating-point PCM for {key}")
        tone = engine_tone(pcm, sample_rate, band)
        layers[key] = (sample_rate, pcm, tone)
    tones_per_rpm = layers['on_low'][2] / 3200
    out = np.zeros((len(t), 2))
    for low, high, weight in [('on_low', 'on_midhigh', np.sqrt(load)),
                              ('off_lower', 'off_midhigh', np.sqrt(1 - load))]:
        lower = layers[low][2] / tones_per_rpm
        upper = layers[high][2] / tones_per_rpm
        band = np.clip((rpm - lower) / (upper - lower), 0, 1)
        for key, gain in [(low, np.cos(band * np.pi/2)), (high, np.sin(band * np.pi/2))]:
            sr, pcm, tone = layers[key]
            anchor = tone / tones_per_rpm
            position = np.cumsum(rpm * sr / (anchor * rate)) % len(pcm)
            index = position.astype(np.int64)
            fraction = (position - index)[:, None]
            samples = pcm[index] + fraction * (pcm[(index + 1) % len(pcm)] - pcm[index])
            trim = (0.13 if key.startswith("on") else 0.075) / np.sqrt(np.mean(pcm**2))
            out += samples * (trim * gain * weight)[:, None]
            print(f"{key}: {tone:.1f} Hz, relative tuning {anchor:.0f} RPM")
    out = resample_poly(out, 1, 2, axis=0)
    fade = np.linspace(0, 1, 960)[:, None]
    out[:len(fade)] *= fade
    out[-len(fade):] *= 1 - fade
    out *= min(1., .9 / abs(out).max())
    wavfile.write(folder / "Procar-drive.wav", rate // 2, (32767*out).round().astype(np.int16))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    render(parser.parse_args().folder)
