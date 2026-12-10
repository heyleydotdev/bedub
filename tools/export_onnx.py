"""Export a Sinhala VITS voice to ONNX and check parity against Coqui.

Developer-only; CI never runs this. Everything defaults to the selected voice's
pinned upstream checkpoint and this machine's cache, so the short command is:

    python tools/export_onnx.py            # Sanjaya
    python tools/export_onnx.py --voice roshan

``--voice`` picks a row of ``VOICES`` (sanjaya by default). It loads the voice's
upstream repository at its pinned revision (downloading the checkpoint and config
into ``$BEDUB_ONNX_CACHE`` when missing), wraps ``Vits.inference`` with both random
draws as graph inputs, exports ``<Voice>_<step>.onnx`` (opset 17, fp32, dynamic
axes), and compares stock Coqui, the wrapper and ONNX Runtime on the same noise.

Sanjaya's fixed noise lives in ``tools/parity_noise.npz`` so its published asset
stays reproducible; every other voice captures its noise into
``$BEDUB_ONNX_CACHE/parity_noise_<voice>.npz`` at seed 1234.

Graph inputs (all required):

    x               int64   [1, T_text]    token ids from the model tokenizer
    x_lengths       int64   [1]
    sdp_noise       float32 [1, 2, T_text] noise for the duration predictor
    z_noise         float32 [1, 192, N]    noise for z_p; N must be >= the decoder
                                           frame count T_dec, which is only known
                                           inside the graph, so pass a buffer at
                                           least as long as the longest expected
                                           utterance (the graph slices the first
                                           T_dec frames itself)
    noise_scale     float32 []             stock inference_noise_scale
    noise_scale_dp  float32 []             stock inference_noise_scale_dp
    length_scale    float32 []             stock length_scale

Graph output: ``wav`` float32 [1, 1, T_wav].

Batch is 1 in practice: the alignment path is built for the first batch element,
so the batch axis is declared dynamic but the runtime must pass one sentence.

The fixed noise vectors live in ``tools/parity_noise.npz``; later runs load them
instead of reseeding, so the parity number is reproducible.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
from dataclasses import dataclass
from pathlib import Path

import numpy as np


@dataclass(frozen=True)
class Voice:
    """One upstream voice: where it comes from and the default output names."""

    repo: str
    revision: str
    checkpoint: str
    config: str
    onnx: str
    evidence: str
    listen_prefix: str


VOICES = {
    "sanjaya": Voice(
        "dialoglk/SinhalaVITS-TTS-M1",
        "033d0ed3a3783a782cbc6c2b06ddb794b159f11b",
        "Sanjaya_170000.pth",
        "Sanjaya_config.json",
        "Sanjaya_170000.onnx",
        "evidence.md",
        "sanjaya",
    ),
    "roshan": Voice(
        "dialoglk/SinhalaVITS-TTS-M2",
        "910605269fd5ab31177129458655d3c5a36b8529",
        "Roshan_270000.pth",
        "Roshan_config.json",
        "Roshan_270000.onnx",
        "evidence_roshan.md",
        "roshan",
    ),
    "nipunika": Voice(
        "dialoglk/SinhalaVITS-TTS-F1",
        "0a695a76ebcdb8b0cfb73e49b37814e67d1e893c",
        "Nipunika_210000.pth",
        "Nipunika_config.json",
        "Nipunika_210000.onnx",
        "evidence_nipunika.md",
        "nipunika",
    ),
    "sanuki": Voice(
        "dialoglk/SinhalaVITS-TTS-F2",
        "db11f510c2459ebe9e3f92c04daed7a8fa3af4c8",
        "Sanuki_190000.pth",
        "Sanuki_config.json",
        "Sanuki_190000.onnx",
        "evidence_sanuki.md",
        "sanuki",
    ),
}
DEFAULT_VOICE = "sanjaya"
TEST_TEXT = "hāyi kohomada oyālaṭa?"  # from the model config's test_sentences
TOOLS_DIR = Path(__file__).resolve().parent
CACHE_DIR = Path(
    os.environ.get("BEDUB_ONNX_CACHE", Path(os.environ.get("TEMP", "/tmp")) / "opencode" / "bedub-onnx")
)


def default_noise(voice: str) -> Path:
    # Sanjaya's vectors are committed, so re-exports use the same noise.
    if voice == "sanjaya":
        return TOOLS_DIR / "parity_noise.npz"
    return CACHE_DIR / f"parity_noise_{voice}.npz"


# ---------------------------------------------------------------------------
# Export-safe spline math
# ---------------------------------------------------------------------------
# The stock unconstrained spline uses boolean-mask indexing and in-place slice
# assignment, neither of which ONNX can trace. This version computes the spline
# for every element on clamped inputs and selects with torch.where; the math for
# in-range values is identical. It is patched into the two modules that call it
# only for the wrapper and the export; the stock Coqui reference runs unpatched.

import torch
import torch.nn.functional as F

_MIN_BIN_WIDTH = 1e-3
_MIN_BIN_HEIGHT = 1e-3
_MIN_DERIVATIVE = 1e-3
_TAIL_EPS = 1e-4


def _searchsorted(bin_locations: torch.Tensor, inputs: torch.Tensor) -> torch.Tensor:
    return torch.sum(inputs[..., None] >= bin_locations, dim=-1) - 1


def _replace_ends(x: torch.Tensor, first: float, last: float) -> torch.Tensor:
    """Overwrite the first and last entry without in-place slice assignment."""
    head = torch.full_like(x[..., :1], first)
    tail = torch.full_like(x[..., :1], last)
    return torch.cat([head, x[..., 1:-1], tail], dim=-1)


def _rational_quadratic_spline(
    inputs,
    unnormalized_widths,
    unnormalized_heights,
    unnormalized_derivatives,
    *,
    inverse,
    left,
    right,
    bottom,
    top,
    min_bin_width=_MIN_BIN_WIDTH,
    min_bin_height=_MIN_BIN_HEIGHT,
    min_derivative=_MIN_DERIVATIVE,
):
    num_bins = unnormalized_widths.shape[-1]

    widths = F.softmax(unnormalized_widths, dim=-1)
    widths = min_bin_width + (1 - min_bin_width * num_bins) * widths
    cumwidths = torch.cumsum(widths, dim=-1)
    cumwidths = torch.cat([torch.zeros_like(cumwidths[..., :1]), cumwidths], dim=-1)
    cumwidths = (right - left) * cumwidths + left
    cumwidths = _replace_ends(cumwidths, left, right)
    widths = cumwidths[..., 1:] - cumwidths[..., :-1]

    derivatives = min_derivative + F.softplus(unnormalized_derivatives)

    heights = F.softmax(unnormalized_heights, dim=-1)
    heights = min_bin_height + (1 - min_bin_height * num_bins) * heights
    cumheights = torch.cumsum(heights, dim=-1)
    cumheights = torch.cat([torch.zeros_like(cumheights[..., :1]), cumheights], dim=-1)
    cumheights = (top - bottom) * cumheights + bottom
    cumheights = _replace_ends(cumheights, bottom, top)
    heights = cumheights[..., 1:] - cumheights[..., :-1]

    bin_idx = _searchsorted(cumheights if inverse else cumwidths, inputs)[..., None]

    input_cumwidths = cumwidths.gather(-1, bin_idx)[..., 0]
    input_bin_widths = widths.gather(-1, bin_idx)[..., 0]
    input_cumheights = cumheights.gather(-1, bin_idx)[..., 0]
    delta = heights / widths
    input_delta = delta.gather(-1, bin_idx)[..., 0]
    input_derivatives = derivatives.gather(-1, bin_idx)[..., 0]
    input_derivatives_plus_one = derivatives[..., 1:].gather(-1, bin_idx)[..., 0]
    input_heights = heights.gather(-1, bin_idx)[..., 0]

    if inverse:
        a = (inputs - input_cumheights) * (
            input_derivatives + input_derivatives_plus_one - 2 * input_delta
        ) + input_heights * (input_delta - input_derivatives)
        b = input_heights * input_derivatives - (inputs - input_cumheights) * (
            input_derivatives + input_derivatives_plus_one - 2 * input_delta
        )
        c = -input_delta * (inputs - input_cumheights)
        discriminant = b.pow(2) - 4 * a * c
        # The stock code asserts discriminant >= 0; clamping keeps the graph valid
        # if a value sneaks outside its bin. In-range inputs never hit the clamp.
        root = (2 * c) / (-b - torch.sqrt(torch.clamp_min(discriminant, 0.0)))
        outputs = root * input_bin_widths + input_cumwidths
        theta_one_minus_theta = root * (1 - root)
        denominator = input_delta + (
            (input_derivatives + input_derivatives_plus_one - 2 * input_delta) * theta_one_minus_theta
        )
        derivative_numerator = input_delta.pow(2) * (
            input_derivatives_plus_one * root.pow(2)
            + 2 * input_delta * theta_one_minus_theta
            + input_derivatives * (1 - root).pow(2)
        )
        logabsdet = torch.log(derivative_numerator) - 2 * torch.log(denominator)
        return outputs, -logabsdet

    theta = (inputs - input_cumwidths) / input_bin_widths
    theta_one_minus_theta = theta * (1 - theta)
    numerator = input_heights * (input_delta * theta.pow(2) + input_derivatives * theta_one_minus_theta)
    denominator = input_delta + (
        (input_derivatives + input_derivatives_plus_one - 2 * input_delta) * theta_one_minus_theta
    )
    outputs = input_cumheights + numerator / denominator
    derivative_numerator = input_delta.pow(2) * (
        input_derivatives_plus_one * theta.pow(2)
        + 2 * input_delta * theta_one_minus_theta
        + input_derivatives * (1 - theta).pow(2)
    )
    logabsdet = torch.log(derivative_numerator) - 2 * torch.log(denominator)
    return outputs, logabsdet


def export_piecewise_rational_quadratic_transform(
    inputs,
    unnormalized_widths,
    unnormalized_heights,
    unnormalized_derivatives,
    inverse=False,
    tails=None,
    tail_bound=1.0,
    min_bin_width=_MIN_BIN_WIDTH,
    min_bin_height=_MIN_BIN_HEIGHT,
    min_derivative=_MIN_DERIVATIVE,
):
    if tails is not None and tails != "linear":
        raise ValueError(f"{tails} tails are not implemented")

    constant = float(np.log(np.exp(1 - min_derivative) - 1))
    boundary = torch.full_like(unnormalized_derivatives[..., :1], constant)
    unnormalized_derivatives = torch.cat(
        [boundary, unnormalized_derivatives, boundary], dim=-1
    )

    inside = (inputs >= -tail_bound) & (inputs <= tail_bound)
    clamped = torch.clamp(inputs, -tail_bound + _TAIL_EPS, tail_bound - _TAIL_EPS)
    outputs, logabsdet = _rational_quadratic_spline(
        clamped,
        unnormalized_widths,
        unnormalized_heights,
        unnormalized_derivatives,
        inverse=inverse,
        left=-tail_bound,
        right=tail_bound,
        bottom=-tail_bound,
        top=tail_bound,
        min_bin_width=min_bin_width,
        min_bin_height=min_bin_height,
        min_derivative=min_derivative,
    )
    return torch.where(inside, outputs, inputs), torch.where(inside, logabsdet, torch.zeros_like(logabsdet))


_ORIGINAL_SPLINE: dict[str, object] = {}


def patch_spline() -> None:
    import TTS.tts.layers.vits.networks as networks
    import TTS.tts.layers.vits.stochastic_duration_predictor as sdp

    for module in (networks, sdp):
        name = module.__name__
        if name not in _ORIGINAL_SPLINE:
            _ORIGINAL_SPLINE[name] = (
                module,
                getattr(module, "piecewise_rational_quadratic_transform", None),
            )
        module.piecewise_rational_quadratic_transform = export_piecewise_rational_quadratic_transform


def unpatch_spline() -> None:
    for module, original in _ORIGINAL_SPLINE.values():
        if original is not None:
            module.piecewise_rational_quadratic_transform = original


# ---------------------------------------------------------------------------
# Graph wrapper
# ---------------------------------------------------------------------------


def _flip_channels(x: torch.Tensor, channels: int) -> torch.Tensor:
    """torch.flip(x, [1]) as a constant index-select (DirectML-safe)."""
    index = torch.arange(channels - 1, -1, -1, device=x.device)
    return torch.index_select(x, 1, index)


def _generate_path(duration: torch.Tensor, text_mask: torch.Tensor) -> torch.Tensor:
    """TTS.utils.helpers.generate_path without baking the frame count.

    duration: [1, T_text] ceil durations; text_mask: [1, T_text]. Batch is 1.
    Repeats one frame per unit of duration, so the frame count stays dynamic.
    """
    repeats = duration[0].to(torch.int64)  # [T_text]
    cum_duration = torch.cumsum(repeats, dim=0)  # [T_text]
    seq = torch.repeat_interleave(torch.ones_like(repeats), repeats, dim=0)
    seq = torch.cumsum(seq, dim=0) - 1  # 0..T_dec-1, dynamic
    path = (cum_duration[:, None] > seq[None, :]).to(torch.float32)  # [T_text, T_dec]
    shifted = torch.cat([torch.zeros_like(path[:1, :]), path[:-1, :]], dim=0)
    return ((path - shifted) * text_mask[0][:, None]).unsqueeze(0)


class VitsInference(torch.nn.Module):
    def __init__(self, model):
        super().__init__()
        self.model = model

    def forward(self, x, x_lengths, sdp_noise, z_noise, noise_scale, noise_scale_dp, length_scale):
        model = self.model

        x, m_p, logs_p, x_mask = model.text_encoder(x, x_lengths)

        # Stochastic duration predictor, reverse path from Vits.inference.
        dp = model.duration_predictor
        h = dp.pre(x)
        h = dp.convs(h, x_mask)
        h = dp.proj(h) * x_mask

        flows = list(reversed(dp.flows))
        flows = flows[:-2] + [flows[-1]]  # stock drops one useless vflow
        z = sdp_noise * noise_scale_dp
        for flow in flows:
            z = _flip_channels(z, 2)
            z = flow(z, x_mask, g=h, reverse=True)
        logw = z[:, :1]

        w = torch.exp(logw) * x_mask * length_scale
        w_ceil = torch.ceil(w)

        attn = _generate_path(w_ceil.squeeze(1), x_mask.squeeze(1))
        y_mask = torch.clamp(attn.sum(dim=1, keepdim=True), max=1.0)

        m_p = torch.matmul(attn.transpose(1, 2), m_p.transpose(1, 2)).transpose(1, 2)
        logs_p = torch.matmul(attn.transpose(1, 2), logs_p.transpose(1, 2)).transpose(1, 2)

        # z_noise arrives at least as long as T_dec; gather the first T_dec frames.
        frame_index = (torch.cumsum(torch.ones_like(m_p), dim=-1) - 1).to(torch.int64)
        z_p = m_p + torch.gather(z_noise, 2, frame_index) * torch.exp(logs_p) * noise_scale

        z = z_p
        for flow in reversed(model.flow.flows):
            z = _flip_channels(z, model.flow.channels)
            z = flow(z, y_mask, g=None, reverse=True)

        wav = model.waveform_decoder((z * y_mask)[:, :, : model.max_inference_len], g=None)
        return wav


# ---------------------------------------------------------------------------
# Loading and noise capture
# ---------------------------------------------------------------------------


def load_model(checkpoint: Path, config: Path, use_cuda: bool):
    from TTS.utils.synthesizer import Synthesizer

    synth = Synthesizer(tts_checkpoint=str(checkpoint), tts_config_path=str(config), use_cuda=use_cuda)
    model = synth.tts_model
    model.eval()
    return synth, model


def encode_text(model, text: str) -> torch.Tensor:
    ids = model.tokenizer.text_to_ids(text)
    return torch.as_tensor(ids, dtype=torch.long).unsqueeze(0)


def run_stock(model, x, x_lengths, sdp_noise=None, z_noise=None, seed=1234):
    """Run stock inference, substituting the given noise draws when provided.

    Returns (waveform, sdp_noise, z_noise). With no noise given, records the two
    torch.randn draws; with noise given, feeds them back so the stock reference
    uses exactly the same tensors as the exported graph.
    """
    given = [sdp_noise, z_noise]
    recorded = []
    orig_randn = torch.randn
    orig_randn_like = torch.randn_like

    def next_noise(generated):
        index = len(recorded)
        out = given[index] if index < 2 and given[index] is not None else generated
        recorded.append(out.detach().clone())
        return out

    def randn(*args, **kwargs):
        return next_noise(orig_randn(*args, **kwargs))

    def randn_like(tensor, *args, **kwargs):
        return next_noise(orig_randn_like(tensor, *args, **kwargs))

    torch.manual_seed(seed)
    torch.randn = randn
    torch.randn_like = randn_like
    try:
        with torch.no_grad():
            out = model.inference(x, aux_input={"x_lengths": x_lengths})["model_outputs"]
    finally:
        torch.randn = orig_randn
        torch.randn_like = orig_randn_like

    return out.detach(), recorded[0].detach(), recorded[1].detach()


def run_wrapper(model, x, x_lengths, sdp_noise, z_noise, scales):
    wrapper = VitsInference(model).eval()
    with torch.no_grad():
        return wrapper(x, x_lengths, sdp_noise, z_noise, *scales)


# ---------------------------------------------------------------------------
# Parity
# ---------------------------------------------------------------------------


def log_mel(wav: torch.Tensor, audio_cfg) -> np.ndarray:
    from TTS.utils.audio.torch_transforms import wav_to_mel

    mel = wav_to_mel(
        wav.float().cpu(),
        n_fft=audio_cfg.fft_size,
        num_mels=audio_cfg.num_mels,
        sample_rate=audio_cfg.sample_rate,
        hop_length=audio_cfg.hop_length,
        win_length=audio_cfg.win_length,
        fmin=audio_cfg.mel_fmin,
        fmax=audio_cfg.mel_fmax,
        center=False,
    )
    return mel.numpy()


def correlation(a: np.ndarray, b: np.ndarray) -> float:
    a = a.reshape(-1).astype(np.float64)
    b = b.reshape(-1).astype(np.float64)
    return float(np.corrcoef(a, b)[0, 1])


# ---------------------------------------------------------------------------
# ONNX Runtime
# ---------------------------------------------------------------------------


def run_onnx(onnx_path: Path, feeds: dict, provider: str | None):
    import onnxruntime as ort

    so = ort.SessionOptions()
    so.enable_profiling = True
    so.log_severity_level = 2
    providers = [provider] if provider else ort.get_available_providers()
    session = ort.InferenceSession(str(onnx_path), sess_options=so, providers=providers)
    out = session.run(["wav"], feeds)[0]
    profile_path = session.end_profiling()
    used = set()
    fallback = {}
    try:
        with open(profile_path, encoding="utf-8") as fh:
            events = json.load(fh)
        for event in events:
            args = event.get("args", {})
            provider_name = args.get("provider")
            if not provider_name:
                continue
            used.add(provider_name)
            if provider is not None and provider_name != provider:
                op = args.get("op_name") or event.get("name", "?")
                fallback[op] = fallback.get(op, 0) + 1
    finally:
        try:
            os.remove(profile_path)
        except OSError:
            pass
    return out, sorted(used), fallback, session.get_providers()


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------


def fetch_upstream(dest: Path, name: str, voice: Voice) -> Path:
    from huggingface_hub import hf_hub_download

    return Path(
        hf_hub_download(
            repo_id=voice.repo,
            filename=name,
            revision=voice.revision,
            local_dir=str(dest.parent),
        )
    )


def resolve(path: Path, name: str, voice: Voice) -> Path:
    if path.exists():
        return path
    print(f"{name} not found at {path}; downloading {voice.repo}@{voice.revision}")
    return fetch_upstream(path, name, voice)


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--voice", choices=sorted(VOICES), default=DEFAULT_VOICE)
    parser.add_argument("--checkpoint", type=Path, help="default: $BEDUB_ONNX_CACHE/model/<checkpoint>")
    parser.add_argument("--config", type=Path, help="default: $BEDUB_ONNX_CACHE/model/<config>")
    parser.add_argument("--out", type=Path, help="default: $BEDUB_ONNX_CACHE/model/<voice>.onnx")
    parser.add_argument("--text", default=TEST_TEXT)
    parser.add_argument("--noise", type=Path, help="fixed noise vectors; defaults per voice")
    parser.add_argument("--seed", type=int, default=1234, help="seed used when capturing noise")
    parser.add_argument("--listen-dir", type=Path, default=CACHE_DIR / "listen")
    parser.add_argument("--evidence", type=Path, help="default: $BEDUB_ONNX_CACHE/<voice evidence>")
    parser.add_argument("--skip-dml", action="store_true")
    parser.add_argument("--min-correlation", type=float, default=0.99)
    return parser.parse_args(argv)


def main(argv=None) -> int:
    args = parse_args(argv)
    voice = VOICES[args.voice]
    name = args.voice.capitalize()
    model_dir = CACHE_DIR / "model"
    args.checkpoint = args.checkpoint or model_dir / voice.checkpoint
    args.config = args.config or model_dir / voice.config
    args.out = args.out or model_dir / voice.onnx
    args.noise = args.noise or default_noise(args.voice)
    args.evidence = args.evidence or CACHE_DIR / voice.evidence

    checkpoint = resolve(args.checkpoint, voice.checkpoint, voice)
    config = resolve(args.config, voice.config, voice)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.listen_dir.mkdir(parents=True, exist_ok=True)

    use_cuda = torch.cuda.is_available()
    device = torch.device("cuda" if use_cuda else "cpu")
    print(f"device: {device}")
    synth, model = load_model(checkpoint, config, use_cuda)
    model.to(device)

    x = encode_text(synth.tts_model, args.text).to(device)
    x_lengths = torch.tensor([x.shape[1]], dtype=torch.long, device=device)
    scales = (
        torch.tensor(model.inference_noise_scale, dtype=torch.float32, device=device),
        torch.tensor(model.inference_noise_scale_dp, dtype=torch.float32, device=device),
        torch.tensor(model.length_scale, dtype=torch.float32, device=device),
    )
    print(f"text ids: {x.shape[1]} tokens")

    # The stock reference must not use our replacement, or the comparison is moot.
    from TTS.tts.layers.vits import stochastic_duration_predictor as _sdp

    assert _sdp.piecewise_rational_quadratic_transform is not export_piecewise_rational_quadratic_transform, (
        "stock reference must run Coqui's original spline"
    )

    loaded = False
    if args.noise.exists():
        data = np.load(args.noise)
        sdp_noise = torch.from_numpy(data["sdp_noise"]).to(device)
        z_noise = torch.from_numpy(data["z_noise"]).to(device)
        if tuple(sdp_noise.shape) == (1, 2, x.shape[1]):
            loaded = True
            print(f"loaded fixed noise from {args.noise}")
    if not loaded:
        if args.noise.exists():
            raise SystemExit(
                f"{args.noise} holds noise for a different text; pass --noise <other-file> "
                "instead of overwriting the committed vectors"
            )
        print(f"capturing stock noise (seed {args.seed})")
        reference, sdp_noise, z_noise = run_stock(model, x, x_lengths, seed=args.seed)
        np.savez(args.noise, sdp_noise=sdp_noise.cpu().numpy(), z_noise=z_noise.cpu().numpy())
        print(f"saved {args.noise}")
    else:
        reference, _, _ = run_stock(model, x, x_lengths, sdp_noise, z_noise, seed=args.seed)

    sdp_noise = sdp_noise.to(device)
    z_noise = z_noise.to(device)

    # The stock reference above ran Coqui's original boolean-mask spline. Patch
    # the export-safe spline only now, for the wrapper comparison and export.
    patch_spline()
    assert _sdp.piecewise_rational_quadratic_transform is export_piecewise_rational_quadratic_transform

    wrapped = run_wrapper(model, x, x_lengths, sdp_noise, z_noise, scales)
    wrap_mel = log_mel(reference, model.config.audio)
    wrap_corr = correlation(wrap_mel, log_mel(wrapped, model.config.audio))
    print(f"stock vs wrapper log-mel correlation: {wrap_corr:.8f}")

    example = (x, x_lengths, sdp_noise, z_noise, *scales)

    wrapper = VitsInference(model).eval()
    print(f"exporting {args.out}")
    torch.onnx.export(
        wrapper,
        example,
        str(args.out),
        export_params=True,
        opset_version=17,
        do_constant_folding=True,
        input_names=["x", "x_lengths", "sdp_noise", "z_noise", "noise_scale", "noise_scale_dp", "length_scale"],
        output_names=["wav"],
        dynamic_axes={
            "x": {0: "batch", 1: "text"},
            "x_lengths": {0: "batch"},
            "sdp_noise": {0: "batch", 2: "text"},
            "z_noise": {0: "batch", 2: "frames"},
            "wav": {0: "batch", 2: "samples"},
        },
        dynamo=False,
    )

    feeds = {name: tensor.detach().cpu().numpy() for name, tensor in zip(
        ["x", "x_lengths", "sdp_noise", "z_noise", "noise_scale", "noise_scale_dp", "length_scale"], example
    )}

    cpu_out, _, _, _ = run_onnx(args.out, feeds, "CPUExecutionProvider")
    cpu_corr = correlation(wrap_mel, log_mel(torch.from_numpy(cpu_out), model.config.audio))
    print(f"stock vs ONNX CPU log-mel correlation: {cpu_corr:.8f}")

    dml_note = "onnxruntime-directml not installed"
    dml_corr = None
    dml_used = []
    if not args.skip_dml:
        try:
            import onnxruntime as ort

            if "DmlExecutionProvider" in ort.get_available_providers():
                dml_out, dml_used, fallback, providers = run_onnx(args.out, feeds, "DmlExecutionProvider")
                dml_corr = correlation(wrap_mel, log_mel(torch.from_numpy(dml_out), model.config.audio))
                print(f"stock vs ONNX DirectML log-mel correlation: {dml_corr:.8f}")
                heavy = {"Conv", "FusedConv", "ConvTranspose", "MatMul", "FusedMatMul", "LayerNormalization"}
                heavy_fallback = sorted(heavy & set(fallback))
                fallback_text = ", ".join(f"{op}x{count}" for op, count in sorted(fallback.items()))
                dml_note = (
                    f"session providers: {providers}; ops on DML: {dml_used}; "
                    f"{sum(fallback.values())} shape/index ops on CPU ({fallback_text}); "
                    + (
                        f"heavy float ops fell back: {heavy_fallback}"
                        if heavy_fallback
                        else "no heavy float ops fell back"
                    )
                )
            else:
                dml_note = f"DmlExecutionProvider unavailable; available: {ort.get_available_providers()}"
        except Exception as exc:  # report, do not hide a parity failure
            dml_note = f"DirectML run failed: {exc}"
            print(dml_note)

    onnx_corr = max(cpu_corr, dml_corr if dml_corr is not None else -1.0)
    print(f"best ONNX correlation: {onnx_corr:.8f}")

    from TTS.utils.audio.numpy_transforms import save_wav

    sr = model.config.audio.sample_rate
    pytorch_wav = args.listen_dir / f"{voice.listen_prefix}_pytorch.wav"
    onnx_wav = args.listen_dir / f"{voice.listen_prefix}_onnx.wav"
    save_wav(wav=reference.squeeze().cpu().numpy(), path=str(pytorch_wav), sample_rate=sr)
    save_wav(wav=np.asarray(cpu_out).squeeze(), path=str(onnx_wav), sample_rate=sr)

    size = args.out.stat().st_size
    digest = sha256(args.out)
    command = "python " + " ".join([sys.argv[0], *sys.argv[1:]])
    evidence = f"""# {name} ONNX export evidence

- Command: `{command}`
- Upstream: `{voice.repo}` @ `{voice.revision}`
- ONNX: `{args.out}`
- ONNX size: {size} bytes ({size / 1024 / 1024:.2f} MiB)
- ONNX SHA-256: `{digest}`
- Test text: `{args.text}`
- Tokens: {x.shape[1]}, decoder frames: {z_noise.shape[-1]} noise buffer
- Stock Coqui (original spline) vs wrapper (patched, PyTorch) log-mel correlation: {wrap_corr:.8f}
- Stock Coqui (original spline) vs ONNX CPU log-mel correlation: {cpu_corr:.8f}
- Stock Coqui (original spline) vs ONNX DirectML log-mel correlation: {dml_corr if dml_corr is None else f"{dml_corr:.8f}"}
- DirectML notes: {dml_note}
- Listening: `{pytorch_wav}`, `{onnx_wav}`
"""
    args.evidence.parent.mkdir(parents=True, exist_ok=True)
    args.evidence.write_text(evidence, encoding="utf-8")
    print(evidence.encode("ascii", "replace").decode("ascii"))

    if onnx_corr < args.min_correlation:
        print(f"PARITY FAILED: {onnx_corr:.6f} < {args.min_correlation}")
        return 1
    print(f"PARITY OK: {onnx_corr:.6f} >= {args.min_correlation}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
