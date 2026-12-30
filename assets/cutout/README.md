# What's in front

`u2netp.onnx` finds who or what stands in front in a photo, for the depth effect of the photo clock. Phones run it in their browser and fetch it from the page that installs.

It's the small model of [U²-Net](https://github.com/xuebinqin/U-2-Net) by Xuebin Qin and others (Apache 2.0), from [BritishWerewolf/U-2-Netp](https://huggingface.co/BritishWerewolf/U-2-Netp), with its weights in half precision: `float16.convert_float_to_float16(model, keep_io_types=True)` of `onnxconverter-common`.
