package shop.order;

import shop.inventory.InventoryService;

@Service
public class OrderServiceImpl implements OrderService {
  @Autowired
  private OrderMapper orders;
  @Autowired
  private InventoryService inventory;

  @Override
  @Transactional
  public void cancelOrder(long id) {
    checkOrderStatus(id);
    orders.cancel(id);
    release(id);
  }

  private void checkOrderStatus(long id) {
    if (!orders.isOpen(id)) throw new IllegalStateException();
  }

  private void release(long id) {
    inventory.releaseStock(id);
  }

  @Override
  public boolean canCancel(long id) {
    return orders.isOpen(id);
  }
}
