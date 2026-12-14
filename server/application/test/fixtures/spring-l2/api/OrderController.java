package shop.order;

@RestController
@RequestMapping("/orders")
public class OrderController {
  @Autowired
  private OrderService service;

  @PostMapping("/{id}/cancel")
  public void cancel(@PathVariable long id) {
    service.cancelOrder(id);
  }

  @GetMapping("/{id}")
  public boolean find(@PathVariable long id) {
    return service.canCancel(id);
  }
}
