# Driver settings

## Driver settings (NVIDIA app)

The profile the figures above were measured with, on Game Ready driver 621.40, set in
the NVIDIA app (Graphics).
One setting matters for the numbers: **Low Latency Mode off**. **Smooth Motion was off
for every figure in these pages**: none of the frame rates here comes from the driver's
frame generation. It is an option for play on the cards and drivers that offer it (the
RTX 50 series), set for the program only, and never for measuring. Power Management
Mode and Resizable BAR are part of the tested profile but showed no measurable change
in the layer's copy timings.

**Program Settings:** add `target\release\victory.exe` as a program, then set:

| Setting | Value | Notes |
|---|---|---|
| Smooth Motion | Off for the figures; your choice for play | the driver's frame generation (RTX 50 series): play can feel smoother; it was off for every number in these pages and must be off when measuring |
| Power Management Mode | Prefer maximum performance | tested profile; no measurable change |
| Resizable BAR | Enabled | tested profile; no measurable change. Needs Resizable BAR (Above 4G decoding) on in the motherboard's firmware |
| Image Scaling | Off | |
| RTX Dynamic Vibrance | Off | |
| Low Latency Mode | Global (Off) | left to the global setting |

(The NVIDIA app's Program Settings page for victory.exe, with the values listed above.)

**Global Settings:**

| Setting | Value | Notes |
|---|---|---|
| Low Latency Mode | **Off** | measured: with it on, the title's frame and the layer's run one after the other and the frame pins at 71.4 ms (about 14 fps) |
| Smooth Motion | Off | on globally, the driver forces Low Latency Mode to Ultra, with the same pin: turn it on per program only |
| Shader Cache | Size: Unlimited, Shader Compiler: Off | the title makes ~25,000 host pipelines; a capped cache evicts them and they are compiled again. Shader Compiler off as tested |
| Power Management Mode | Prefer maximum performance | tested profile; no measurable change |
| Vertical Sync | Use the 3D application setting | |
| Max Frame Rate | Off | |

(The NVIDIA app's Global Settings page, with the values listed above.)
