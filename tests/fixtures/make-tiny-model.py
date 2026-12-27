"""Create a tiny GGUF model with random weights for integration tests.

The model has the real Qwen3.5 tokenizer and chat template but knows nothing. It
proves that Eclipse can start llama.cpp, load a model, apply the template and get
schema-constrained output. It says nothing about classification quality.

    python make-tiny-model.py <llama.cpp checkout> <output.gguf>

Needs `gguf` (llama.cpp/gguf-py) and `numpy`. Nothing is downloaded.
"""

import sys
from pathlib import Path

import gguf
import numpy as np

EMBEDDING, HEADS, FEED_FORWARD, LAYERS = 64, 4, 128, 2


def main(checkout, output):
    vocabulary = gguf.GGUFReader(checkout / "models/ggml-vocab-qwen35.gguf")
    template = (checkout / "models/templates/Qwen3.5-4B.jinja").read_text(encoding="utf-8")
    writer = gguf.GGUFWriter(output, "qwen3")
    writer.add_name("Eclipse random test model")
    writer.add_block_count(LAYERS)
    writer.add_context_length(4096)
    writer.add_embedding_length(EMBEDDING)
    writer.add_feed_forward_length(FEED_FORWARD)
    writer.add_head_count(HEADS)
    writer.add_head_count_kv(HEADS)
    writer.add_layer_norm_rms_eps(1e-6)
    writer.add_rope_freq_base(1000000.0)
    for field in vocabulary.fields.values():
        if field.name.startswith("tokenizer.") and field.name != "tokenizer.chat_template":
            array = field.types[0] == gguf.GGUFValueType.ARRAY
            writer.add_key_value(field.name, field.contents(), field.types[0], field.types[-1] if array else None)
    writer.add_chat_template(template)

    tokens = len(vocabulary.fields["tokenizer.ggml.tokens"].data)
    random = np.random.default_rng(7)

    def tensor(name, *shape):
        writer.add_tensor(name, (random.standard_normal(shape) * 0.05).astype(np.float32))

    def ones(name, size):
        writer.add_tensor(name, np.ones(size, dtype=np.float32))

    tensor("token_embd.weight", tokens, EMBEDDING)
    for layer in range(LAYERS):
        block = f"blk.{layer}"
        ones(f"{block}.attn_norm.weight", EMBEDDING)
        ones(f"{block}.ffn_norm.weight", EMBEDDING)
        ones(f"{block}.attn_q_norm.weight", EMBEDDING // HEADS)
        ones(f"{block}.attn_k_norm.weight", EMBEDDING // HEADS)
        for part in ("attn_q", "attn_k", "attn_v", "attn_output"):
            tensor(f"{block}.{part}.weight", EMBEDDING, EMBEDDING)
        tensor(f"{block}.ffn_gate.weight", FEED_FORWARD, EMBEDDING)
        tensor(f"{block}.ffn_up.weight", FEED_FORWARD, EMBEDDING)
        tensor(f"{block}.ffn_down.weight", EMBEDDING, FEED_FORWARD)
    ones("output_norm.weight", EMBEDDING)
    writer.write_header_to_file()
    writer.write_kv_data_to_file()
    writer.write_tensors_to_file()
    writer.close()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(Path(sys.argv[1]), Path(sys.argv[2]))
