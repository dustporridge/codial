package mall;
@Service
class StockService {
    StockMapper mapper;
    public void reserve() { mapper.reserve(); }
    public void release() { mapper.release(); }
}
