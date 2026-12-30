// Host side of core/Main.hs: a WASI reactor with a small C interface.
import { WASI } from "@bjorn3/browser_wasi_shim";

export interface KelEvent {
  type: string;
  sequence: number;
  aid: string;
  digest: string;
  signatures: number;
  receipts: number;
}

interface Exports extends WebAssembly.Exports {
  memory: WebAssembly.Memory;
  _initialize(): void;
  hs_init(argc: number, argv: number): void;
  malloc(size: number): number;
  free(ptr: number): void;
  read_kel(ptr: number, size: number): number;
}

export type ReadKel = (log: Uint8Array) => KelEvent[];

/** Start the module. The returned function throws the parser's refusal. */
export async function loadCore(wasm: BufferSource): Promise<ReadKel> {
  const wasi = new WASI([], [], []);
  const { instance } = await WebAssembly.instantiate(wasm, {
    wasi_snapshot_preview1: wasi.wasiImport,
  });
  const core = instance.exports as Exports;
  wasi.initialize({ exports: core });
  core.hs_init(0, 0);

  return (log) => {
    const input = core.malloc(log.length);
    new Uint8Array(core.memory.buffer).set(log, input);
    const output = core.read_kel(input, log.length);
    // read_kel may have grown the memory, which detaches earlier views.
    const size = new DataView(core.memory.buffer).getUint32(output, true);
    const json = new TextDecoder().decode(
      new Uint8Array(core.memory.buffer, output + 4, size),
    );
    core.free(output);
    core.free(input);
    const result = JSON.parse(json);
    if (result.error !== undefined) throw new Error(result.error);
    return result.events;
  };
}
