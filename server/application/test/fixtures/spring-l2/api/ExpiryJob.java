package shop.order;

@Component
public class ExpiryJob {
  @Autowired
  private OrderService service;

  @Scheduled(fixedRate = 1000)
  public void run() {
    service.cancelOrder(42L);
  }
}
