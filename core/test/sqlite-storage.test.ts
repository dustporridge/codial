import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { Codial } from '../src/kernel/codial.js';

const temps: string[] = [];

afterEach(async () => {
  for (const dir of temps.splice(0)) {
    await fs.rm(dir, { recursive: true, force: true });
  }
});

describe('SQLite 分层存储与按需查询（better-sqlite3）', () => {
  it('在 workspace-5 上自动物化 codial.db 并支持 L3->L2->L1 分层按需取数', async () => {
    const tmp = await fs.mkdtemp(path.join(os.tmpdir(), 'codial-sqlite-'));
    temps.push(tmp);

    const projDir = path.join(tmp, 'demo-backend');
    await fs.mkdir(path.join(projDir, 'src', 'controller'), { recursive: true });
    await fs.mkdir(path.join(projDir, 'src', 'service'), { recursive: true });
    await fs.mkdir(path.join(projDir, 'src', 'mapper'), { recursive: true });

    await fs.writeFile(
      path.join(projDir, 'src', 'controller', 'OrderController.java'),
      `package com.demo.controller;
import org.springframework.web.bind.annotation.*;
import com.demo.service.OrderService;
@RestController
@RequestMapping("/api/orders")
public class OrderController {
  private final OrderService orderService;
  public OrderController(OrderService orderService) { this.orderService = orderService; }
  @GetMapping
  public String list() { return orderService.list(); }
}`,
      'utf8',
    );
    await fs.writeFile(
      path.join(projDir, 'src', 'service', 'OrderService.java'),
      `package com.demo.service;
import org.springframework.stereotype.Service;
import com.demo.mapper.OrderMapper;
@Service
public class OrderService {
  private final OrderMapper orderMapper;
  public OrderService(OrderMapper orderMapper) { this.orderMapper = orderMapper; }
  public String list() { return orderMapper.selectAll(); }
}`,
      'utf8',
    );
    await fs.writeFile(
      path.join(projDir, 'src', 'mapper', 'OrderMapper.java'),
      `package com.demo.mapper;
import org.apache.ibatis.annotations.Mapper;
@Mapper
public interface OrderMapper {
  String selectAll();
}`,
      'utf8',
    );

    const wsDir = path.join(tmp, 'ws');
    const codial = new Codial(wsDir);
    await codial.init('sqlite-test');
    await codial.addProject({ path: projDir });
    await codial.scan();

    // 验证 codial.db 已生成
    const dbStat = await fs.stat(path.join(wsDir, 'codial', 'codial.db'));
    expect(dbStat.size).toBeGreaterThan(0);

    // L1 分层分页查询（仅摘要）
    const projId = (await codial.listWorkspaceProjects())[0]!.id;
    const fnUnits = await codial.projectUnits(projId, { layer: 'function', page: 1, pageSize: 20 });
    expect(fnUnits.total).toBeGreaterThanOrEqual(1);
    expect(fnUnits.items[0]!.fqn).toContain('OrderService');

    // L2 功能链路物化读取
    const fcs = await codial.functionalChains(projId);
    expect(fcs.length).toBeGreaterThanOrEqual(1);
    const orderFC = fcs.find((f) => f.label.includes('OrderService'));
    expect(orderFC).toBeDefined();

    // L2 -> L1 链路内类预览
    const previews = await codial.fchainUnits(orderFC!.id);
    expect(previews.length).toBeGreaterThanOrEqual(2);

    // L3 业务模块物化 + 模块->功能链路预览
    await codial.proposePlan([
      {
        id: 'order',
        name: '订单模块',
        members: [{ unitId: orderFC!.anchorUnitId, file: orderFC!.anchorFile, belong: 'primary' }],
      },
    ]);
    await codial.applyPlan('agent');

    const modFchains = await codial.moduleFchains('order');
    expect(modFchains).not.toBeNull();
    expect(modFchains!.chains.some((c) => c.id === orderFC!.id)).toBe(true);
  });
});
