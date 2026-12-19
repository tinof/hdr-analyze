# Converting with a rented GPU (Modal)

Most of a conversion is spent measuring the brightness of every frame. An NVIDIA GPU does that in
minutes. A CPU can need hours for a 4K movie. If you have no NVIDIA GPU, `mkvdovi_modal.py` rents one
for that part only, in your own account at [Modal](https://modal.com), a cloud service billed by the
second.

```bash
uv run mkvdovi_modal.py movie.mkv --keep-source
```

The script checks the file on your computer, uploads it, measures it on the GPU, fetches two small
result files, deletes the upload and converts on your computer. The conversion itself never runs at
Modal. At the default analysis quality, the Dolby Vision metadata was the same, byte for byte, as from a
conversion on the CPU, checked on one HLG and one HDR10 clip.

## What you need

- A working `mkvdovi` with its [runtime tools](INSTALLATION.md#runtime-tools). It must be 0.10.0
  or newer: the script stops when `mkvdovi --help` has no `--measure-only` and `--require-measurements`.
- [uv](https://docs.astral.sh/uv/getting-started/installation/), which installs the Modal package for
  the script.
- A Modal account.

The script has been tested on Linux only. It is written for macOS and Windows too.

Download the script from the [latest release](https://github.com/tinof/hdr-analyze/releases/latest). It
works from any folder:

```bash
curl -fsSLO https://github.com/tinof/hdr-analyze/releases/latest/download/mkvdovi_modal.py
```

Download it again when you update `mkvdovi`. The script from v0.10.0 cannot set up the GPU side for
v0.10.1 or newer; it stops before the upload.

In a source checkout the script is `tools/modal_gpu/mkvdovi_modal.py`. There the GPU side builds and runs
the checkout's own code, so keep your `mkvdovi` built from the same checkout.

## Set up Modal once

1. Sign up at [modal.com](https://modal.com/signup).
2. Connect this computer. The command opens your browser:

   ```bash
   uvx modal token new
   ```

3. Set a spend limit on the [Usage & Billing](https://modal.com/settings/usage) page. It caps what you
   pay each month after the free credit is used. At the limit, Modal stops the work
   ([Budgets](https://modal.com/docs/guide/budgets)).

Modal's Starter plan includes $30 of credit each month ([pricing](https://modal.com/pricing), read on
2026-12-19). Modal needs a payment method on file for it. The credit is per workspace, so everything
you run there shares it.

## What it costs and how long it takes

Measured on 2026-12-19 from an ARM server without a GPU. Cost is what Modal's billing report shows.

| Input (4K) | Upload | Measuring | Start to result files | Then, on the server | Cost |
|---|---|---|---|---|---|
| HDR10 episode, 57 min, 9.4 GB | 2 min 53 s | 4 min 21 s (A10) | 11 min 3 s | 18 min 13 s, with `--verify` | $0.10 |
| HLG clip, 62 s, 0.13 GB | 5 s | 10 s (A10) | – | 49 s for the whole run | about $0.01 |

Measuring that episode on the server's own CPU would take about five and a half hours. That is an
estimate from 4 frames per second on a shorter clip.

At $0.10 an episode, the monthly credit covers close to 300 of them. The script asks for a T4, the
cheapest GPU, then an L4, then an A10, and takes the first one that is free. The results are the same
on each. The first run after an update also builds the GPU image. That took 90 seconds of the episode's
11 minutes.

A slow upload can cost more time than the GPU saves. Compare the two:

- **With Modal:** file size divided by your upload speed, plus about 7 minutes for an hour of 4K.
- **On your CPU:** number of frames divided by the frames per second your CPU reaches. Desktop CPUs
  measured 13 to 29 at 4K, so an hour-long episode takes about 50 minutes to 2 hours.

At 20 Mbit/s a 9.4 GB file uploads in about an hour, so a fast desktop CPU gains little.

## Options

Every `mkvdovi` option works after the file name, for example `--look off`, `--mdfix` or `--verify`.
The script sets `--hwaccel`, `--require-gpu` and `--require-measurements` itself and refuses them, as
well as `--legacy-madvr-l1`. It takes one file per run.

- `--measure-only` stops after the result files. To convert later, run the same command without it, or
  `mkvdovi movie.mkv --require-measurements` with the same options. Neither uploads or measures again.
- Leave `--analysis-quality` at its default. `balanced` and `fast` save no time on a GPU, and their
  results differ from a CPU's.
- **The source is deleted after a successful conversion** unless you pass `--keep-source`, as with
  `mkvdovi` itself.

Nothing is uploaded when your `mkvdovi` refuses the file, when usable measurements are already there,
or when there is nothing to measure.

## Your file at Modal

The file goes to a temporary volume in your own account, not to this project. The script deletes it
after measuring, after an error and after Ctrl-C. If the script is killed or loses the network, Modal
drops the volume by itself within minutes. Nothing stays running: the app exists only during the run.

The file name is sent along, because the measurements are tied to it. It is not part of the volume.

## When something goes wrong

| Message or symptom | What to do |
|---|---|
| `Modal: AuthError` | Run `uvx modal token new` |
| `has no --measure-only and --require-measurements` | Update `mkvdovi`, or build it from the checkout |
| `the file's tags claim … video frames` | The file was cut from a longer one and kept its tags. Run the `mkvmerge` command the message shows, then convert the new file |
| `the local mkvdovi refuses this file` | The reason is above the message. It would be refused without Modal too |
| No GPU for a long time | All three GPU types are busy. Wait, or stop with Ctrl-C and try later |
| The conversion fails after measuring | Run the same command again. It finds the measurements and uploads nothing |

## With your own NVIDIA GPU

You do not need Modal. With the Linux x64 or Windows x64 release, or a
[CUDA build](INSTALLATION.md#cuda-analysis-build), `mkvdovi movie.mkv` finds the GPU and uses it. To measure on one of your
computers and convert on another, use `--measure-only` and `--require-measurements`
([CLI reference](CLI_REFERENCE.md)).

For the GPU check that contributors run on Modal, see
[CUDA_PIPELINE.md](CUDA_PIPELINE.md#automated-parity-gate).
