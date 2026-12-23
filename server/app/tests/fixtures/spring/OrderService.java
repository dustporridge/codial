package mall;
@Service
class OrderService {
    OrderMapper mapper;
    StockService stock;
    public void create() { mapper.insert(); }
    public void cancel() { validate(); mapper.cancel(); stock.release(); }
    private void validate() {}
}
