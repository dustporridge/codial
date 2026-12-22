package mall;
@RestController
class OrderController {
    OrderService orders;
    StockService stock;
    @PostMapping("/orders/create")
    public void create() { orders.create(); stock.reserve(); }
    @PostMapping("/orders/cancel")
    public void cancel() { orders.cancel(); }
    @PostMapping("/orders/expire")
    public void expire() { orders.cancel(); }
}
