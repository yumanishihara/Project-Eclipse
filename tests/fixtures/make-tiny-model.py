"""Create a GGUF model with random weights for integration tests.

The model has the real Qwen3.5 architecture, tokenizer and chat template but knows
nothing. It proves that Eclipse can start llama.cpp, load a model, apply the template
and get schema-constrained output. It says nothing about classification quality.

    python make-tiny-model.py <llama.cpp checkout> <output.gguf> [tiny|4b]

`tiny` is about 25 MB. `4b` has exactly the layers and sizes of Qwen3.5-4B and needs 9 GB
of disk space. `llama-quantize <output> <file> Q4_K_M` then gives a file that loads and uses
memory like the real model.

Needs `gguf` (llama.cpp/gguf-py) and `numpy`. Nothing is downloaded.
"""

import sys
from pathlib import Path

import gguf
import numpy as np

# Hidden size, layers, feed-forward size, heads, key/value heads and head size of the full
# attention layers; heads, value heads and head size of the linear attention layers.
SIZES = {
    "tiny": (64, 4, 128, 4, 2, 16, 2, 4, 16),
    "4b": (2560, 32, 9216, 16, 4, 256, 16, 32, 128),
}
FULL_ATTENTION_INTERVAL, CONVOLUTION = 4, 4


def main(checkout, output, size="tiny"):
    hidden, layers, feed_forward, heads, kv_heads, head, linear_heads, value_heads, linear_head = SIZES[size]
    vocabulary = gguf.GGUFReader(checkout / "models/ggml-vocab-qwen35.gguf")
    template = (checkout / "models/templates/Qwen3.5-4B.jinja").read_text(encoding="utf-8")
    writer = gguf.GGUFWriter(output, "qwen35")
    writer.add_name(f"Eclipse random test model ({size})")
    writer.add_block_count(layers)
    writer.add_context_length(262144)
    writer.add_embedding_length(hidden)
    writer.add_feed_forward_length(feed_forward)
    writer.add_head_count(heads)
    writer.add_head_count_kv(kv_heads)
    writer.add_key_length(head)
    writer.add_value_length(head)
    writer.add_layer_norm_rms_eps(1e-6)
    writer.add_rope_freq_base(10000000.0)
    writer.add_rope_dimension_count(head // 4)
    writer.add_rope_dimension_sections([11, 11, 10, 0] if head == 256 else [1, 1, 0, 0])
    writer.add_full_attention_interval(FULL_ATTENTION_INTERVAL)
    writer.add_ssm_conv_kernel(CONVOLUTION)
    writer.add_ssm_state_size(linear_head)
    writer.add_ssm_group_count(linear_heads)
    writer.add_ssm_time_step_rank(value_heads)
    writer.add_ssm_inner_size(value_heads * linear_head)
    writer.add_file_type(gguf.LlamaFileType.MOSTLY_F16)
    for field in vocabulary.fields.values():
        if field.name.startswith("tokenizer.") and field.name != "tokenizer.chat_template":
            array = field.types[0] == gguf.GGUFValueType.ARRAY
            writer.add_key_value(field.name, field.contents(), field.types[0], field.types[-1] if array else None)
    writer.add_chat_template(template)

    tokens = len(vocabulary.fields["tokenizer.ggml.tokens"].data)
    random = np.random.default_rng(7)
    cache = {}

    def tensor(name, *shape):
        # Layers may share their random numbers, so that a large model fits into memory.
        if shape not in cache:
            cache[shape] = (random.standard_normal(shape, dtype=np.float32) * 0.02).astype(np.float16)
        writer.add_tensor(name, cache[shape])

    def ones(name, size, value=1):
        writer.add_tensor(name, np.full(size, value, dtype=np.float32))

    tensor("token_embd.weight", tokens, hidden)
    keys, values = linear_heads * linear_head, value_heads * linear_head
    for layer in range(layers):
        block = f"blk.{layer}"
        ones(f"{block}.attn_norm.weight", hidden)
        ones(f"{block}.post_attention_norm.weight", hidden)
        if (layer + 1) % FULL_ATTENTION_INTERVAL == 0:
            tensor(f"{block}.attn_q.weight", heads * head * 2, hidden)
            tensor(f"{block}.attn_k.weight", kv_heads * head, hidden)
            tensor(f"{block}.attn_v.weight", kv_heads * head, hidden)
            tensor(f"{block}.attn_output.weight", hidden, heads * head)
            ones(f"{block}.attn_q_norm.weight", head)
            ones(f"{block}.attn_k_norm.weight", head)
        else:
            tensor(f"{block}.attn_qkv.weight", keys * 2 + values, hidden)
            tensor(f"{block}.attn_gate.weight", values, hidden)
            ones(f"{block}.ssm_conv1d.weight", (keys * 2 + values, CONVOLUTION))
            ones(f"{block}.ssm_dt.bias", value_heads)
            ones(f"{block}.ssm_a", value_heads, -1)  # Decay: a positive value would grow without limit.
            tensor(f"{block}.ssm_beta.weight", value_heads, hidden)
            tensor(f"{block}.ssm_alpha.weight", value_heads, hidden)
            ones(f"{block}.ssm_norm.weight", linear_head)
            tensor(f"{block}.ssm_out.weight", hidden, values)
        tensor(f"{block}.ffn_gate.weight", feed_forward, hidden)
        tensor(f"{block}.ffn_up.weight", feed_forward, hidden)
        tensor(f"{block}.ffn_down.weight", hidden, feed_forward)
    ones("output_norm.weight", hidden)
    writer.write_header_to_file()
    writer.write_kv_data_to_file()
    writer.write_tensors_to_file()
    writer.close()


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4) or sys.argv[-1] not in SIZES and len(sys.argv) == 4:
        sys.exit(__doc__)
    main(Path(sys.argv[1]), Path(sys.argv[2]), *sys.argv[3:])
