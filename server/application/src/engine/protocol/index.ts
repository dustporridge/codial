import { z } from 'zod';

export const version = 1;
const index = z.number().int().nonnegative();
export const methods = {
  'engine.initialize': {
    params: z.object({}),
    result: z.object({ version: z.literal(version) }),
  },
  'routes.match': {
    params: z.object({ endpoints: z.array(z.string()), requests: z.array(z.string()) }),
    result: z.array(z.tuple([index, index])),
  },
  'files.fingerprints': {
    params: z.object({ files: z.array(z.string()) }),
    result: z.array(z.string().regex(/^\d+:\d+$/).nullable()),
  },
};
export type Operation = keyof typeof methods;
export type Params<K extends Operation> = z.infer<typeof methods[K]['params']>;
export type Result<K extends Operation> = z.infer<typeof methods[K]['result']>;

export interface AnalysisEngine {
  request<K extends Operation>(method: K, params: Params<K>): Promise<Result<K>>;
  close(): void;
}
