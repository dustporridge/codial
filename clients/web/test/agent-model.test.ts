import { expect, it, vi } from 'vitest';
import { modelError, preferredModel, rememberModel } from '@/domain/agentModel';

it('explains model catalog rejection and preserves unrelated failures', () => {
  expect(modelError("The 'example' model is not supported: model_not_in_accessible_catalog")).toContain('模型 example');
  expect(modelError('network unavailable')).toBe('network unavailable');
});

it('restores manual choices only for the same agent and an advertised model', () => {
  const values = new Map<string, string>();
  vi.stubGlobal('localStorage', {setItem: values.set.bind(values), getItem: values.get.bind(values)});
  try {
    const option = {id:'model', name:'Model', type:'select', currentValue:'a',
      options:[{name:'B', value:'b'}]};
    rememberModel('codex', 'b');
    expect(preferredModel('codex', [option])).toBe('b');
    expect(preferredModel('other', [option])).toBeUndefined();
    expect(preferredModel('codex', [{...option, options:[]}])).toBeUndefined();
  } finally {
    vi.unstubAllGlobals();
  }
});
