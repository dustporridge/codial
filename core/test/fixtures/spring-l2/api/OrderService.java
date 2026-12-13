package shop.order;

public interface OrderService {
  void cancelOrder(long id);
  boolean canCancel(long id);
}
